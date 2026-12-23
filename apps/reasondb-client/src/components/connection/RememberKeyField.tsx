import { isTauriRuntime } from '@/lib/runtime'

interface RememberKeyFieldProps {
  id: string
  checked: boolean
  onChange: (checked: boolean) => void
  disabled?: boolean
}

/** Browser only: the desktop app always keeps keys in its own store. */
export function RememberKeyField({ id, checked, onChange, disabled }: RememberKeyFieldProps) {
  if (isTauriRuntime()) return null

  return (
    <div className="flex items-start gap-2">
      <input
        id={id}
        type="checkbox"
        checked={checked}
        onChange={(e) => onChange(e.target.checked)}
        disabled={disabled}
        aria-describedby={`${id}-help`}
        className="mt-0.5 h-3.5 w-3.5 shrink-0 accent-action"
      />
      <div className="text-[13px] leading-[18px]">
        <label htmlFor={id} className="text-subtext-1">
          Remember key in this browser
        </label>
        <p id={`${id}-help`} className="text-overlay-0">
          If unchecked, the key is forgotten when this tab closes.
        </p>
      </div>
    </div>
  )
}
