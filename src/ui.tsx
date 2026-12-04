import * as DialogPrimitive from '@radix-ui/react-dialog'
import { Slot } from '@radix-ui/react-slot'
import { cva, type VariantProps } from 'class-variance-authority'
import { clsx, type ClassValue } from 'clsx'
import { CircleAlert, CircleCheck, NotebookPen, X } from 'lucide-react'
import { forwardRef, useState, type ComponentPropsWithoutRef, type CSSProperties, type ReactNode } from 'react'
import { twMerge } from 'tailwind-merge'
import { bridge } from './bridge'
import type { Preferences } from './ledger'
import { t } from './i18n'

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs))
}

const buttonVariants = cva('button inline-flex items-center justify-center gap-2 whitespace-nowrap', {
  variants: {
    variant: {
      default: 'button-primary',
      outline: 'button-outline',
      ghost: 'button-ghost',
      danger: 'button-danger',
    },
    size: {
      default: 'button-normal',
      sm: 'button-small',
      icon: 'button-icon',
    },
  },
  defaultVariants: { variant: 'default', size: 'default' },
})

interface ButtonProps extends ComponentPropsWithoutRef<'button'>, VariantProps<typeof buttonVariants> {
  asChild?: boolean
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button({
  variant, size, className, asChild = false, type = 'button', ...props
}, ref) {
  const Element = asChild ? Slot : 'button'
  return <Element ref={ref} type={asChild ? undefined : type} className={cn(buttonVariants({ variant, size }), className)} {...props} />
})

export const Dialog = DialogPrimitive.Root
export const DialogTrigger = DialogPrimitive.Trigger
export const DialogClose = DialogPrimitive.Close

export function DialogContent({ title, description, children, className }: {
  title: string
  description: string
  children: ReactNode
  className?: string
}) {
  return (
    <DialogPrimitive.Portal>
      <DialogPrimitive.Overlay className="dialog-overlay" />
      <DialogPrimitive.Content className={cn('dialog-panel', className)}>
        <header className="dialog-header">
          <div>
            <DialogPrimitive.Title>{title}</DialogPrimitive.Title>
            <DialogPrimitive.Description>{description}</DialogPrimitive.Description>
          </div>
          <DialogClose asChild>
            <Button variant="ghost" size="icon" aria-label={t('Close dialog')}><X /></Button>
          </DialogClose>
        </header>
        {children}
      </DialogPrimitive.Content>
    </DialogPrimitive.Portal>
  )
}

export function Brand({ compact = false }: { compact?: boolean }) {
  return (
    <div className={cn('brand', compact && 'brand-compact')}>
      <span className="brand-mark"><NotebookPen aria-hidden="true" /></span>
      <span>{t('Focus Ledger')}</span>
    </div>
  )
}

function Wallpaper({ source }: { source: string }) {
  const [failed, setFailed] = useState(false)
  if (failed) return null
  return <img className="wallpaper" src={source} alt="" onError={() => setFailed(true)} />
}

export function Atmosphere({ wallpaperPath }: { wallpaperPath: string | null }) {
  const source = wallpaperPath ? bridge.wallpaperSource(wallpaperPath) : null
  return (
    <div className="atmosphere" aria-hidden="true">
      <div className="atmosphere-sun" />
      {source && <Wallpaper source={source} key={source} />}
    </div>
  )
}

export function glassStyle(preferences: Pick<Preferences, 'glassOpacity'> & Partial<Preferences>): CSSProperties {
  const accent = preferences.accentColor && /^#[\da-f]{6}$/i.test(preferences.accentColor)
    ? preferences.accentColor
    : '#E8B15C'
  return {
    '--glass-opacity': Math.min(95, Math.max(20, preferences.glassOpacity)) / 100,
    // Tint strength and radius drive the Blocks, so one control reaches every event.
    '--event-tint': Math.min(0.6, Math.max(0.08, (preferences.eventTint ?? 22) / 100)),
    '--block-radius': `${Math.min(16, Math.max(0, preferences.blockRadius ?? 6))}px`,
    '--amber': accent,
  } as CSSProperties
}

export interface NoticeData { text: string; isError?: boolean }

export function Notice({ data }: { data: NoticeData | null }) {
  if (!data) return null
  const Icon = data.isError ? CircleAlert : CircleCheck
  return (
    <div className={cn('notice', data.isError && 'notice-error')} role={data.isError ? 'alert' : 'status'}>
      <Icon aria-hidden="true" />
      <span>{data.text}</span>
    </div>
  )
}