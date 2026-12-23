import { useSyncExternalStore } from 'react'

/** Tailwind's `md`. Below it, panels that sit side by side cover each other instead. */
export const NARROW_SCREEN = '(max-width: 767.98px)'

export function useMediaQuery(query: string): boolean {
  return useSyncExternalStore(
    (onChange) => {
      const media = window.matchMedia(query)
      media.addEventListener('change', onChange)
      return () => media.removeEventListener('change', onChange)
    },
    () => window.matchMedia(query).matches,
  )
}
