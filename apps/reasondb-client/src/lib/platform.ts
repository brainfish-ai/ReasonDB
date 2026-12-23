export const isApplePlatform = /mac|iphone|ipad/i.test(globalThis.navigator?.platform ?? '')

export const RUN_SHORTCUT = isApplePlatform ? '⌘↵' : 'Ctrl ↵'
