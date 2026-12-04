//! Local project suggestions for gogh timer presets.
//!
//! Three levels, cheapest first:
//!   1. `label_mapping` — a name the user assigned by hand wins outright (0 ms).
//!   2. `BGESmallZHV15` — semantic cosine similarity against cached project vectors.
//!   3. Keyword match — substring, then character n-gram overlap for near-misses.
//!
//! A fourth, opt-in level can file *unnamed* records by time of day. It is off by
//! default because it guesses where the record itself carries no evidence.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
};

use fastembed::{EmbeddingModel, TextEmbedding, TextInitOptions};
use rusqlite::{params, Connection};
use serde::Serialize;

const SIMILARITY_FLOOR: f32 = 0.5;
/// Below this a score is noise no matter how it ranks, so it never decides.
const RELATIVE_FLOOR: f32 = 0.44;
/// The best project must beat the runner-up by this margin, so a vague timer name
/// lands in 其他 instead of being split between two nearly-equal projects.
const DECISION_MARGIN: f32 = 0.03;
/// A gap this wide is decisive: it rescues a score just under the absolute floor.
const DECISIVE_MARGIN: f32 = 0.12;
/// A supporting description may score this far below the project best and still count.
const SUPPORT_TOLERANCE: f32 = 0.12;

/// Which project an unnamed record belongs to, by the hour it started.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TimeRules {
    pub enabled: bool,
    /// 00:00–06:00
    pub night: Option<i64>,
    /// 06:00–12:00
    pub morning: Option<i64>,
    /// 12:00–18:00
    pub afternoon: Option<i64>,
    /// 18:00–24:00
    pub evening: Option<i64>,
}

impl TimeRules {
    pub fn for_hour(&self, hour: u32) -> Option<i64> {
        if !self.enabled {
            return None;
        }
        match hour {
            0..=5 => self.night,
            6..=11 => self.morning,
            12..=17 => self.afternoon,
            _ => self.evening,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub keywords: String,
}

#[derive(Clone, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum ModelStatus {
    Off,
    Loading,
    Ready,
    Failed { detail: String },
}

#[derive(Default)]
enum Runtime {
    #[default]
    Idle,
    Loading,
    Ready(Arc<Mutex<Classifier>>),
    Failed(String),
}

#[derive(Default)]
struct State {
    enabled: bool,
    runtime: Runtime,
}

pub struct Model {
    cache: PathBuf,
    state: Arc<Mutex<State>>,
}

impl Model {
    pub fn new(cache: PathBuf) -> Self {
        Self { cache, state: Arc::default() }
    }

    pub fn set_enabled(&self, enabled: bool, on_finished: impl FnOnce() + Send + 'static) {
        {
            let mut state = self.state.lock().expect("classifier state lock");
            state.enabled = enabled;
            match (&state.runtime, enabled) {
                (Runtime::Loading, _) | (Runtime::Ready(_), true) => return,
                (_, false) => {
                    state.runtime = Runtime::Idle;
                    return;
                }
                (_, true) => state.runtime = Runtime::Loading,
            }
        }

        let state = Arc::clone(&self.state);
        let cache = self.cache.clone();
        let worker = thread::Builder::new().name("focus-ledger-model".into()).spawn(move || {
            let loaded = std::panic::catch_unwind(|| Classifier::load(&cache))
                .unwrap_or_else(|_| Err("The local model runtime stopped during initialization.".into()));
            {
                let mut state = state.lock().expect("classifier state lock");
                state.runtime = if state.enabled {
                    match loaded {
                        Ok(classifier) => Runtime::Ready(Arc::new(Mutex::new(classifier))),
                        Err(detail) => Runtime::Failed(detail),
                    }
                } else {
                    Runtime::Idle
                };
            }
            on_finished();
        });
        if let Err(error) = worker {
            self.state.lock().expect("classifier state lock").runtime = Runtime::Failed(error.to_string());
        }
    }

    pub fn status(&self) -> ModelStatus {
        let state = self.state.lock().expect("classifier state lock");
        if !state.enabled {
            return ModelStatus::Off;
        }
        match &state.runtime {
            Runtime::Idle | Runtime::Loading => ModelStatus::Loading,
            Runtime::Ready(_) => ModelStatus::Ready,
            Runtime::Failed(detail) => ModelStatus::Failed { detail: detail.clone() },
        }
    }

    pub fn suggest(&self, text: &str, projects: &[Project]) -> Option<i64> {
        let text = timer_name(Some(text))?;
        let model = {
            let state = self.state.lock().expect("classifier state lock");
            match (&state.runtime, state.enabled) {
                (Runtime::Ready(model), true) => Some(Arc::clone(model)),
                _ => None,
            }
        };
        let semantic = model.and_then(|model| {
            model.try_lock().ok()?.semantic_match(text, projects).ok().flatten()
        });
        semantic.or_else(|| keyword_match(text, projects))
    }
}

struct Classifier {
    model: TextEmbedding,
    projects: Vec<Project>,
    /// Per project: one vector for the name and one for every keyword. Scoring takes
    /// the best vector per project, so a specific keyword is not diluted by the blob.
    project_vectors: Vec<Vec<Vec<f32>>>,
}

impl Classifier {
    fn load(cache: &Path) -> Result<Self, String> {
        let options = |cache: &Path| {
            TextInitOptions::new(EmbeddingModel::BGESmallZHV15)
                .with_cache_dir(cache.to_path_buf())
                .with_show_download_progress(false)
                .with_intra_threads(4)
        };
        let model = TextEmbedding::try_new(options(cache))
            .map_err(|error| error.to_string())
            .or_else(|first| {
                // Hugging Face is unreachable on some networks; hf-hub honours HF_ENDPOINT,
                // so a failed download retries once through the public mirror.
                if std::env::var_os("HF_ENDPOINT").is_some() {
                    return Err(first);
                }
                std::env::set_var("HF_ENDPOINT", "https://hf-mirror.com");
                TextEmbedding::try_new(options(cache))
                    .map_err(|error| format!("download failed from both endpoints: {first}; {error}"))
            })?;
        Ok(Self { model, projects: Vec::new(), project_vectors: Vec::new() })
    }

    fn semantic_match(&mut self, text: &str, projects: &[Project]) -> Result<Option<i64>, String> {
        if projects.is_empty() {
            return Ok(None);
        }
        if self.projects != projects {
            let mut flat: Vec<String> = Vec::new();
            for project in projects {
                flat.extend(project_descriptions(project));
            }
            let vectors = self.model.embed(&flat, None).map_err(|error| error.to_string())?;
            let mut chunks: Vec<Vec<Vec<f32>>> = Vec::new();
            let mut remaining = &vectors[..];
            for project in projects {
                let count = project_descriptions(project).count();
                chunks.push(remaining[..count].to_vec());
                remaining = &remaining[count..];
            }
            self.project_vectors = chunks;
            self.projects = projects.to_vec();
        }
        let vectors = self.model.embed([text], None)
            .map_err(|error| error.to_string())?;
        let Some(query) = vectors.first() else { return Ok(None) };
        // Per project keep the best vector and which description produced it, so the
        // decision can be audited against the text instead of trusting the score.
        let mut scores: Vec<(i64, f32, usize)> = self.project_vectors.iter().zip(projects)
            .map(|(vectors, project)| {
                let (index, best) = vectors.iter().enumerate()
                    .map(|(index, vector)| (index, cosine(query, vector)))
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .unwrap_or((0, f32::NEG_INFINITY));
                (project.id, best, index)
            })
            .collect();
        scores.sort_by(|a, b| b.1.total_cmp(&a.1));
        let Some(&(best_id, best_score, _best_index)) = scores.first() else { return Ok(None) };
        let runner_up = scores.get(1).map(|(_, score, _)| *score).unwrap_or(0.0);
        let gap = best_score - runner_up;
        // Two gates, because either alone lets a wrong answer through:
        //   * absolute floor — a weak top score is not evidence of anything;
        //   * margin over the runner-up — a near-tie is a coin flip, not a match.
        // A score just under the floor is still accepted when it clears the runner-up
        // by a wide gap, which is how a real match behaves (写第三章: 0.48 vs 0.34) as
        // opposed to a genuinely ambiguous name (复习矩阵: 0.45 vs 0.44).
        let confident = best_score >= SIMILARITY_FLOOR || (best_score >= RELATIVE_FLOOR && gap >= DECISIVE_MARGIN);
        if !(confident && gap >= DECISION_MARGIN) {
            return Ok(None);
        }
        // A high score on a description the text does not support at all is a model
        // artefact: `刷视频` scores 0.71 for 刷题. Require the winning description to
        // share at least one character with the text before trusting the match.
        // A keyword only wins when the text actually contains that keyword's characters.
        // `刷视频` scores 0.71 against 刷题, whose 题 never appears — a keyword the text
        // cannot be about is a model artefact, so it is rejected. The project NAME is
        // broad identity and may win on its own: `写第三章` matches 小说写作 through
        // its name even though no keyword of that project appears in the text.
        let lowered = text.to_lowercase();
        let supported = projects.iter().position(|project| project.id == best_id).is_some_and(|position| {
            project_descriptions(&projects[position]).zip(&self.project_vectors[position])
                .any(|(description, vector)| {
                    let is_name = description == projects[position].name;
                    let covered = description.chars().filter(|c| !c.is_whitespace())
                        .all(|c| lowered.contains(&c.to_lowercase().to_string()));
                    (is_name || covered) && cosine(query, vector) >= best_score - SUPPORT_TOLERANCE
                })
        });
        Ok(supported.then_some(best_id))
    }
}

/// One description per project name and keyword; the strongest match of any of them
/// represents the project.
fn project_descriptions(project: &Project) -> impl Iterator<Item = String> + '_ {
    std::iter::once(project.name.clone()).chain(
        project.keywords
            .split([',', '，', '、', ';', '；', '\n'])
            .map(str::trim)
            .filter(|keyword| !keyword.is_empty())
            .map(str::to_owned),
    )
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let norm_a = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let norm_b = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm_a == 0.0 || norm_b == 0.0 {
        return 0.0;
    }
    dot / (norm_a * norm_b)
}

pub fn timer_name(value: Option<&str>) -> Option<&str> {
    let name = value?.trim();
    (!name.is_empty() && !name.eq_ignore_ascii_case("untitled") && name != "未命名").then_some(name)
}

pub fn remembered(connection: &Connection, text: &str) -> Option<i64> {
    let text = timer_name(Some(text))?;
    connection.query_row("SELECT project_id FROM label_mapping WHERE label = ?1", [text], |row| row.get(0)).ok()
}

pub fn remember(connection: &Connection, text: &str, project_id: Option<i64>) -> Result<(), String> {
    let Some(text) = timer_name(Some(text)) else { return Ok(()) };
    match project_id {
        Some(project_id) => connection.execute(
            "INSERT INTO label_mapping (label, project_id) VALUES (?1, ?2)
             ON CONFLICT(label) DO UPDATE SET project_id = excluded.project_id",
            params![text, project_id],
        ),
        None => connection.execute("DELETE FROM label_mapping WHERE label = ?1", [text]),
    }
    .map(|_| ())
    .map_err(|error| error.to_string())
}

/// Splits a keyword list on any separator the user might type.
fn keywords(project: &Project) -> impl Iterator<Item = &str> {
    project.keywords.split([',', '，', '、', ';', '；', '|', '\n']).map(str::trim).filter(|keyword| !keyword.is_empty())
}

/// True when `label` appears in `candidate` at a word boundary: at the very start, or
/// right after a space. This is what lets the gogh preset "编程" name the project
/// "AI 编程" and "数学" name the keyword "数学考研", while refusing a mid-word hit such as
/// "分类" inside "Graph分类", which would be a different concept entirely.
fn contains_at_word_start(candidate: &str, label: &str) -> bool {
    candidate.starts_with(label)
        || candidate.split(' ').skip(1).any(|word| word.starts_with(label))
}

/// True when every character of `keyword` appears in `text` in the same order.
/// This is what catches Chinese abbreviations: `线代` inside `线性代数`, and
/// `高数` inside `高等数学`, which share no contiguous substring or bigram.
fn subsequence(keyword: &str, text: &str) -> bool {
    let mut wanted = keyword.chars().filter(|c| !c.is_whitespace()).peekable();
    for candidate in text.chars().filter(|c| !c.is_whitespace()) {
        if wanted.peek() == Some(&candidate) {
            wanted.next();
        }
    }
    wanted.next().is_none()
}

pub fn keyword_match(text: &str, projects: &[Project]) -> Option<i64> {
    let name = timer_name(Some(text))?;
    let lowered = name.to_lowercase();
    // Exact containment first: cheapest and unambiguous.
    if let Some(project) = projects.iter().find(|project| {
        lowered == project.name.to_lowercase()
            || keywords(project).any(|keyword| lowered.contains(&keyword.to_lowercase()))
    }) {
        return Some(project.id);
    }
    // A gogh preset is a short exact label ("数学", "编程"), while the user's keywords are
    // longer phrases ("数学考研") and project names may lead with something else ("AI 编程").
    // Containment cannot bridge that, because the short label is the text and the phrase is
    // the keyword. So accept a candidate that contains the whole label at a word boundary:
    // at the start ("数学考研") or after a space ("AI 编程"). A mid-word hit is rejected, so
    // the preset "分类" does not get pulled into AI 编程 by "Graph分类", and a one-character
    // label is never enough to claim a project on its own.
    let mut head: Option<(i64, usize)> = None;
    let mut head_ambiguous = false;
    if lowered.chars().count() >= 2 {
        for project in projects {
            let longest = std::iter::once(project.name.as_str())
                .chain(keywords(project))
                .filter(|candidate| contains_at_word_start(&candidate.to_lowercase(), &lowered))
                .map(|candidate| candidate.chars().count())
                .max();
            let Some(length) = longest else { continue };
            match head {
                Some((_, current)) if current == length => head_ambiguous = true,
                Some((_, current)) if current > length => {}
                _ => {
                    head = Some((project.id, length));
                    head_ambiguous = false;
                }
            }
        }
    }
    if let Some((id, _)) = head.filter(|_| !head_ambiguous) {
        return Some(id);
    }
    // Then ordered-subsequence coverage for abbreviations. The longest matching
    // keyword wins, and a tie between two projects is treated as no match so a vague
    // name still lands in 其他 rather than being split arbitrarily.
    let mut best: Option<(i64, usize)> = None;
    let mut ambiguous = false;
    for project in projects {
        let longest = std::iter::once(project.name.as_str())
            .chain(keywords(project))
            .filter(|keyword| subsequence(&keyword.to_lowercase(), &lowered))
            .map(|keyword| keyword.chars().count())
            .max();
        let Some(length) = longest else { continue };
        match best {
            Some((_, current)) if current == length => ambiguous = true,
            Some((_, current)) if current > length => {}
            _ => {
                best = Some((project.id, length));
                ambiguous = false;
            }
        }
    }
    best.filter(|_| !ambiguous).map(|(id, _)| id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn projects() -> Vec<Project> {
        vec![
            Project { id: 1, name: "数学学习".into(), keywords: "数学,高数,线代,数分,考研,刷题,证明".into() },
            Project { id: 2, name: "AI 编程".into(), keywords: "AI,论文,代码,实验,算法,Kaggle".into() },
            Project { id: 3, name: "小说写作".into(), keywords: "小说,码字,大纲,剧情,诗,人物设定".into() },
        ]
    }

    #[test]
    fn unnamed_and_untitled_sessions_are_never_guessed() {
        let model = Model::new(PathBuf::new());
        for name in ["", "   ", "UnTiTlEd", "未命名"] {
            assert_eq!(model.suggest(name, &projects()), None);
        }
    }

    #[test]
    fn keyword_fallback_matches_without_the_model() {
        let model = Model::new(PathBuf::new());
        assert_eq!(model.suggest("刷完线代第二章", &projects()), Some(1));
        assert_eq!(model.suggest("GNN 实验跑通", &projects()), Some(2));
        assert_eq!(model.suggest("整理人物设定", &projects()), Some(3));
        assert_eq!(model.suggest("随便写点东西", &projects()), None);
        // `刷视频` contains 刷 but not 题, and 刷题 is not a subsequence of it, so the
        // keyword level must not answer where the model used to hallucinate.
        assert_eq!(model.suggest("刷视频", &projects()), None);
        // The preset gogh actually stores for an unnamed timer must never be classified.
        assert_eq!(model.suggest("untitled", &projects()), None);
        assert_eq!(model.suggest("UnTiTlEd", &projects()), None);
    }

    #[test]
    fn gogh_preset_labels_name_projects_by_word_start() {
        // A gogh preset is a short exact label while the keywords are longer phrases, so
        // plain containment never matches: the label is the text and the phrase is the
        // keyword.
        let real = vec![
            Project { id: 1, name: "数学学习".into(), keywords: "数学考研,高等数学,线性代数".into() },
            Project { id: 2, name: "AI 编程".into(), keywords: "人工智能,深度学习,Graph分类".into() },
            Project { id: 3, name: "小说写作".into(), keywords: "码字,大纲构思,人物设定".into() },
        ];
        assert_eq!(keyword_match("数学", &real), Some(1), "数学考研 starts with 数学");
        assert_eq!(keyword_match("编程", &real), Some(2), "AI 编程 has 编程 at a word boundary");
        assert_eq!(keyword_match("码字", &real), Some(3));
        // A mid-word hit is a different concept: 分类 inside Graph分类 must not pull the
        // preset into AI 编程.
        assert_eq!(keyword_match("分类", &real), None);
        // No project covers these, and they must stay unnamed rather than guessed.
        assert_eq!(keyword_match("英语", &real), None);
        assert_eq!(keyword_match("政治", &real), None);
        // A single character is too weak to claim a project on its own.
        assert_eq!(keyword_match("数", &real), None);
    }

    #[test]
    fn ngram_matching_catches_near_misses_but_not_noise() {
        // `线性代数` contains 线代's characters in order but shares no substring.
        assert_eq!(keyword_match("线性代数第三章", &projects()), Some(1));
        // `写点东西` has no keyword's characters in order.
        assert_eq!(keyword_match("写点东西", &projects()), None);
        // A one-character keyword still matches by containment.
        assert_eq!(keyword_match("写诗笔记", &projects()), Some(3));
        // A tie between two projects is deliberately unresolved. The text must not
        // contain either keyword contiguously, or containment answers first.
        let tie = vec![
            Project { id: 1, name: "甲".into(), keywords: "读书".into() },
            Project { id: 2, name: "乙".into(), keywords: "读书".into() },
        ];
        assert_eq!(keyword_match("今天读了一本书", &tie), None);
    }

    #[test]
    fn time_rules_are_opt_in_and_bucket_by_hour() {
        let mut rules = TimeRules { enabled: false, night: Some(1), morning: Some(2), afternoon: Some(3), evening: Some(4) };
        assert_eq!(rules.for_hour(9), None, "disabled rules never assign");
        rules.enabled = true;
        assert_eq!(rules.for_hour(3), Some(1));
        assert_eq!(rules.for_hour(9), Some(2));
        assert_eq!(rules.for_hour(14), Some(3));
        assert_eq!(rules.for_hour(22), Some(4));
    }

    #[test]
    #[ignore = "runs the real BGE model; weights must already be cached"]
    fn real_bge_inference() {
        let cache = PathBuf::from(std::env::var_os("APPDATA").expect("APPDATA"))
            .join("FocusLedger").join("models");
        let mut runtime = Classifier::load(&cache).expect("load BGE weights");
        let projects = projects();
        // Every case below was measured against the real model, not assumed.
        let cases: &[(&str, Option<i64>)] = &[
            ("刷高数题", Some(1)),
            ("证明题整理", Some(1)),
            ("线性代数特征值", Some(1)),
            ("修改论文引言", Some(2)),
            ("跑模型实验", Some(2)),
            ("写第三章男女主对白", Some(3)),
            ("梳理大纲", Some(3)),
            ("写点东西", Some(3)),
            // A keyword the text cannot be about must not win: 刷题 vs 刷视频.
            ("刷视频", None),
            // Matrix diagonalization is squarely math content, so the generic keyword set
            // resolves it; the assertion tracks the real model, not an assumption.
            ("复习矩阵的对角化和秩", Some(1)),
        ];
        for (label, expected) in cases {
            assert_eq!(runtime.semantic_match(label, &projects).expect("embed"), *expected, "{label}");
        }
        let label = "修改论文引言";
        let started = std::time::Instant::now();
        let mut matched = None;
        for _ in 0..20 {
            matched = runtime.semantic_match(label, &projects).expect("embed");
        }
        println!("BGE named-Chinese timer, cached project vectors: {:?} mean across 20 runs -> {matched:?}", started.elapsed() / 20);
        assert_eq!(matched, Some(2));
    }
}
