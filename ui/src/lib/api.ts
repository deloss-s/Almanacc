import { invoke } from "@tauri-apps/api/core";

export interface AppInfo {
  name: string;
  version: string;
  demoMode: boolean;
}

export interface Account {
  id: number;
  kind: string;
  name: string;
  address: string;
  color: string;
}

export interface Folder {
  accountId: number;
  name: string;
}

export interface UnreadCount {
  accountId: number;
  mailbox: string;
  unread: number;
}

export interface Attachment {
  name: string;
  size: number;
}

export interface ThreadRef {
  accountId: number;
  threadId: string;
}

export interface Conversation extends ThreadRef {
  messageId: number;
  senderName: string;
  senderAddress: string;
  recipients: string;
  subject: string;
  snippet: string;
  receivedAt: number;
  messageCount: number;
  unread: boolean;
  starred: boolean;
  hasAttachments: boolean;
}

export interface Message {
  id: number;
  accountId: number;
  mailbox: string;
  senderName: string;
  senderAddress: string;
  recipients: string;
  subject: string;
  snippet: string;
  receivedAt: number;
  unread: boolean;
  starred: boolean;
  attachments: Attachment[];
}

export interface MailChange {
  mailbox?: string;
  unread?: boolean;
  starred?: boolean;
}

export interface MessageState {
  id: number;
  mailbox: string;
  unread: boolean;
  starred: boolean;
}

export interface Draft {
  id: number | null;
  accountId: number;
  to: string;
  cc: string;
  bcc: string;
  subject: string;
  html: string;
  attachments: Attachment[];
  quotedId: number | null;
}

export interface Contact {
  name: string;
  address: string;
}

export interface MessageFrame {
  url: string;
  sandbox: string;
  blockedImages: number;
}

export interface Calendar {
  id: number;
  accountId: number;
  name: string;
  color: string;
  visible: boolean;
  readOnly: boolean;
}

export type EventTime =
  | { kind: "timed"; startsAt: number; endsAt: number }
  | { kind: "allDay"; startDate: string; endDate: string };

export interface CalendarEvent {
  id: number | null;
  calendarId: number;
  title: string;
  time: EventTime;
  location: string;
  description: string;
  guests: string;
  reminderMinutes: number | null;
}

export interface TaskList {
  id: number;
  accountId: number;
  name: string;
}

export interface Task {
  id: number | null;
  listId: number;
  title: string;
  notes: string;
  dueDate: string | null;
  completed: boolean;
}

export interface SyncRun {
  id: number;
  trigger: "app" | "background";
  uiStarted: boolean;
  startedAt: number;
  finishedAt: number | null;
  newMessages: number;
  error: string | null;
}

export const appInfo = () => invoke<AppInfo>("app_info");
export const setDemoMode = (enabled: boolean) =>
  invoke("set_demo_mode", { enabled });
export const uiState = () => invoke<string | null>("ui_state");
export const setUiState = (state: string) => invoke("set_ui_state", { state });
export const syncNow = () => invoke<number>("sync_now");
export const syncRuns = (limit: number) =>
  invoke<SyncRun[]>("sync_runs", { limit });

export const accounts = () => invoke<Account[]>("accounts");
export const folders = () => invoke<Folder[]>("folders");
export const unreadCounts = () => invoke<UnreadCount[]>("unread_counts");
export const conversations = (
  mailbox: string,
  accountId: number | null,
  limit: number,
  offset: number,
) =>
  invoke<Conversation[]>("conversations", {
    mailbox,
    accountId,
    limit,
    offset,
  });
export const searchMessages = (query: string, limit: number) =>
  invoke<Conversation[]>("search_messages", { query, limit });
export const thread = (thread: ThreadRef, mailbox: string) =>
  invoke<Message[]>("thread", { thread, mailbox });
export const messageFrame = (id: number, showImages: boolean) =>
  invoke<MessageFrame>("message_frame", { id, showImages });
export const changeThreads = (
  threads: ThreadRef[],
  mailbox: string,
  change: MailChange,
) => invoke<MessageState[]>("change_threads", { threads, mailbox, change });
export const restoreMessages = (states: MessageState[]) =>
  invoke("restore_messages", { states });
export const draft = (id: number) => invoke<Draft>("draft", { id });
export const saveDraft = (draft: Draft) =>
  invoke<number>("save_draft", { draft });
export const deleteDraft = (id: number) => invoke("delete_draft", { id });
export const sendDraft = (id: number) => invoke("send_draft", { id });
export const contacts = (text: string, limit: number) =>
  invoke<Contact[]>("contacts", { text, limit });

export const calendars = () => invoke<Calendar[]>("calendars");
export const setCalendarVisible = (id: number, visible: boolean) =>
  invoke("set_calendar_visible", { id, visible });
export const events = (
  from: number,
  to: number,
  fromDate: string,
  toDate: string,
) => invoke<CalendarEvent[]>("events", { from, to, fromDate, toDate });
export const saveEvent = (event: CalendarEvent) =>
  invoke<number>("save_event", { event });
export const deleteEvent = (id: number) => invoke("delete_event", { id });

export const taskLists = () => invoke<TaskList[]>("task_lists");
export const tasks = () => invoke<Task[]>("tasks");
export const saveTask = (task: Task) => invoke<number>("save_task", { task });
export const deleteTask = (id: number) => invoke("delete_task", { id });
