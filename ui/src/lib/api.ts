import { invoke } from '@tauri-apps/api/core'

export interface AppInfo {
  name: string
  version: string
  demoMode: boolean
}

export interface MessageSummary {
  id: number
  accountId: number
  senderName: string
  senderAddress: string
  subject: string
  snippet: string
  receivedAt: number
  unread: boolean
}

export interface MessageFrame {
  url: string
  sandbox: string
  blockedImages: number
}

export interface SyncRun {
  id: number
  trigger: 'app' | 'background'
  uiStarted: boolean
  startedAt: number
  finishedAt: number | null
  newMessages: number
  error: string | null
}

export const appInfo = () => invoke<AppInfo>('app_info')
export const setDemoMode = (enabled: boolean) => invoke<undefined>('set_demo_mode', { enabled })
export const messages = (limit: number, offset: number) =>
  invoke<MessageSummary[]>('messages', { limit, offset })
export const searchMessages = (query: string, limit: number) =>
  invoke<MessageSummary[]>('search_messages', { query, limit })
export const messageFrame = (id: number, showImages: boolean) =>
  invoke<MessageFrame>('message_frame', { id, showImages })
export const syncNow = () => invoke<number>('sync_now')
export const syncRuns = (limit: number) => invoke<SyncRun[]>('sync_runs', { limit })
