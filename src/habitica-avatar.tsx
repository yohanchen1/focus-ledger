import { useState, type CSSProperties } from 'react'
import type { AvatarLook } from './ledger'

export const HABITICA_IMG_BASE = 'https://habitica-assets.s3.amazonaws.com/mobileApp/images'

export interface HabiticaClassMeta {
  key: 'warrior' | 'wizard' | 'rogue' | 'healer'
  label: string
  tint: string
}

export function getClassMeta(className?: string | null): HabiticaClassMeta {
  switch ((className ?? '').toLowerCase()) {
    case 'wizard':
    case 'mage':
      return { key: 'wizard', label: '法师', tint: '#76b4d4' }
    case 'rogue':
      return { key: 'rogue', label: '盗贼', tint: '#b689d6' }
    case 'healer':
      return { key: 'healer', label: '医者', tint: '#e4b760' }
    case 'warrior':
    default:
      return { key: 'warrior', label: '战士', tint: '#df786d' }
  }
}

function SpriteLayer({ name, style, className }: { name: string; style?: CSSProperties; className?: string }) {
  const [failed, setFailed] = useState(false)
  if (failed || !name) return null
  return (
    <img
      src={`${HABITICA_IMG_BASE}/${name}.png`}
      alt=""
      aria-hidden="true"
      draggable={false}
      loading="lazy"
      decoding="async"
      className={`hab-sprite-layer ${className ?? ''}`}
      style={style}
      onError={() => setFailed(true)}
    />
  )
}

interface HabiticaAvatarProps {
  look: AvatarLook
  /** Uniform display scale relative to Habitica's official 141x147 pixel canvas. */
  scale?: number
  /** Hide mount & pet for tight portraits (still shows outfit + background). */
  avatarOnly?: boolean
  className?: string
  title?: string
}

/**
 * Renders an official Habitica layered pixel-art avatar directly from
 * habitica-assets.s3.amazonaws.com following Habitica's exact avatar.vue Z-order.
 */
export function HabiticaAvatar({
  look,
  scale = 0.72,
  avatarOnly = false,
  className,
  title,
}: HabiticaAvatarProps) {
  const width = Math.round(141 * scale)
  const height = Math.round(147 * scale)
  const showMount = !avatarOnly && Boolean(look.currentMount)
  const showPet = !avatarOnly && Boolean(look.currentPet)
  const baseTop = showMount ? 0 : 24
  const isKangaroo = showMount && Boolean(look.currentMount?.includes('Kangaroo'))
  const charTop = baseTop + (isKangaroo ? 24 : 0)

  const mountStyle: CSSProperties = { left: 24, top: baseTop }
  const charStyle: CSSProperties = { left: 24, top: charTop }
  const chairSprite = look.chair
    ? (look.chair.startsWith('chair_') ? look.chair : `chair_${look.chair}`)
    : null
  const skinSprite = `skin_${look.skin}${look.sleep ? '_sleep' : ''}`
  const shirtSprite = `${look.size}_shirt_${look.shirt}`
  const armorSprite = look.armor ? `${look.size}_${look.armor}` : null

  return (
    <div
      className={`hab-avatar-box ${className ?? ''}`}
      style={{ width, height }}
      title={title}
    >
      <div
        className="hab-avatar-stage"
        style={{ transform: `scale(${scale})` }}
      >
        {look.background && (
          <SpriteLayer
            name={`background_${look.background}`}
            className="hab-avatar-bg"
          />
        )}

        {showMount && look.currentMount && (
          <SpriteLayer name={`Mount_Body_${look.currentMount}`} style={mountStyle} />
        )}

        {look.visualBuff ? (
          <>
            <SpriteLayer name={look.visualBuff} style={charStyle} />
            {look.hairFlower > 0 && (
              <SpriteLayer name={`hair_flower_${look.hairFlower}`} style={charStyle} />
            )}
          </>
        ) : (
          <>
            {chairSprite && <SpriteLayer name={chairSprite} style={charStyle} />}
            {look.back && <SpriteLayer name={look.back} style={charStyle} />}
            <SpriteLayer name={skinSprite} style={charStyle} />
            <SpriteLayer name={shirtSprite} style={charStyle} />
            <SpriteLayer name="head_0" style={charStyle} />
            {armorSprite && <SpriteLayer name={armorSprite} style={charStyle} />}
            {look.hairBangs > 0 && (
              <SpriteLayer name={`hair_bangs_${look.hairBangs}_${look.hairColor}`} style={charStyle} />
            )}
            {look.hairBase > 0 && (
              <SpriteLayer name={`hair_base_${look.hairBase}_${look.hairColor}`} style={charStyle} />
            )}
            {look.hairMustache > 0 && (
              <SpriteLayer name={`hair_mustache_${look.hairMustache}_${look.hairColor}`} style={charStyle} />
            )}
            {look.hairBeard > 0 && (
              <SpriteLayer name={`hair_beard_${look.hairBeard}_${look.hairColor}`} style={charStyle} />
            )}
            {look.body && <SpriteLayer name={look.body} style={charStyle} />}
            {look.eyewear && <SpriteLayer name={look.eyewear} style={charStyle} />}
            {look.head && <SpriteLayer name={look.head} style={charStyle} />}
            {look.headAccessory && <SpriteLayer name={look.headAccessory} style={charStyle} />}
            {look.hairFlower > 0 && (
              <SpriteLayer name={`hair_flower_${look.hairFlower}`} style={charStyle} />
            )}
            {look.shield && <SpriteLayer name={look.shield} style={charStyle} />}
            {look.weapon && <SpriteLayer name={look.weapon} style={charStyle} />}
          </>
        )}

        {look.sleep && <SpriteLayer name="zzz" style={charStyle} />}

        {showMount && look.currentMount && (
          <SpriteLayer name={`Mount_Head_${look.currentMount}`} style={mountStyle} />
        )}

        {showPet && look.currentPet && (
          <SpriteLayer name={`Pet-${look.currentPet}`} className="hab-avatar-pet" />
        )}
      </div>
    </div>
  )
}
