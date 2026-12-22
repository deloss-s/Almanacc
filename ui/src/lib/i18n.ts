import en from '../locales/en.json'

export type MessageKey = keyof typeof en

/** Returns a UI string and fills in its `{placeholders}`. */
export function t(key: MessageKey, values: Record<string, string | number> = {}): string {
  return en[key].replace(/\{(\w+)\}/g, (placeholder, name: string) =>
    String(values[name] ?? placeholder),
  )
}

/** Formats a time for a list: the time for today, otherwise the date. Uses the system locale. */
export function formatDate(seconds: number, now = new Date()): string {
  const date = new Date(seconds * 1000)
  if (date.toDateString() === now.toDateString()) {
    return date.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' })
  }
  const sameYear = date.getFullYear() === now.getFullYear()
  return date.toLocaleDateString(undefined, {
    day: 'numeric',
    month: 'short',
    year: sameYear ? undefined : 'numeric',
  })
}
