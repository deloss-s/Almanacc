import { Channel, invoke } from "@tauri-apps/api/core";
import type { Service } from "./accounts";

export interface AppInfo {
  name: string;
  version: string;
  demoMode: boolean;
  accountsSupported: boolean;
  desktop: boolean;
}

export interface Account {
  id: number;
  kind: string;
  name: string;
  address: string;
  color: string;
  notify: boolean;
  /** "offline", "signIn:<reason>", "certificate:<server>" or another text. */
  problem: string | null;
  /** Whether mail is switched on, or `null` if the account has no mail. */
  mail: boolean | null;
  /** The same for calendars. */
  calendar: boolean | null;
  /** The same for tasks. */
  tasks: boolean | null;
  /** The same for contacts. */
  contacts: boolean | null;
  /** How the user calls the account. Empty if it has no name of its own. */
  label: string;
  /** Whether the chosen calendars are shown at all. */
  calendarsVisible: boolean;
}

export type Security = "tls" | "startTls" | "none";

export interface Server {
  host: string;
  port: number;
  security: Security;
  /** Fingerprint of the one certificate that the user trusts. */
  certificate: string | null;
}

export interface MailSettings {
  /** The address of a CalDAV server. */
  url: string;
  login: string;
  incoming: Server;
  outgoing: Server;
  days: number;
}

export interface AccountInput {
  id: number | null;
  kind: string;
  label: string;
  name: string;
  address: string;
  color: string;
  notify: boolean;
  settings: MailSettings;
  /** `null` keeps the stored password. */
  password: string | null;
}

export type AccountResult =
  | { status: "saved"; id: number }
  | { status: "certificate"; host: string; fingerprint: string }
  | { status: "signIn"; reason: string }
  | { status: "failed"; reason: string };

export interface AppSettings {
  notifications: boolean;
  reminders: boolean;
  /** `HH:MM`, for what has no time of its own. */
  remindAt: string;
  taskMinutes: number;
  quietHours: boolean;
  quietFrom: string;
  quietTo: string;
  keepRunning: boolean;
}

export interface Notice {
  id: number;
  accountId: number;
  text: string;
}

/** What the core tells the UI without being asked. */
export type HubEvent =
  | { kind: "mailChanged" }
  | { kind: "calendarChanged" }
  | { kind: "tasksChanged" }
  | { kind: "contactsChanged" }
  | { kind: "accountsChanged" }
  | { kind: "notices" }
  | { kind: "syncing"; active: boolean }
  | { kind: "remaining"; accountId: number; messages: number }
  | { kind: "newMail"; messages: number[] };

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
  /** The core's name of the local copy. */
  file?: string | null;
  /** The part of another message that this is. */
  source?: { message: number; index: number } | null;
  /** Set for images inside the text. */
  content_id?: string | null;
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
  cc: string;
  /** Where the sender wants answers, if not at the own address. */
  replyTo: string;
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

/** Somebody to write to, as a suggestion. */
export interface Recipient {
  name: string;
  address: string;
}

export interface ContactList {
  id: number;
  accountId: number;
  name: string;
  /** Holds the contacts that are in no other list. Then a contact can be in several of the others. */
  isMain: boolean;
  visible: boolean;
  readOnly: boolean;
}

export interface Detail {
  /** "home", "work", "mobile", another word, or nothing. */
  label: string;
  value: string;
}

export interface PostalAddress {
  label: string;
  street: string;
  city: string;
  region: string;
  postalCode: string;
  country: string;
}

export interface Contact {
  id: number | null;
  accountId: number;
  lists: number[];
  givenName: string;
  middleName: string;
  familyName: string;
  company: string;
  jobTitle: string;
  emails: Detail[];
  phones: Detail[];
  addresses: PostalAddress[];
  /** "1990-05-01", or "--05-01" without a year. */
  birthday: string | null;
  notes: string;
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
  /** The user has chosen the color. */
  ownColor: boolean;
  /** The calendar of the account itself, which cannot be deleted. */
  isMain: boolean;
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
  /** Minutes before the start, or before the midnight with which a whole day begins. */
  reminders: number[];
  /** Set for a date of a series. */
  series: string | null;
  /** How the series repeats: the value of an `RRULE`. Empty if it has only single dates. */
  repeat: string;
}

export interface TaskList {
  id: number;
  accountId: number;
  name: string;
  color: string;
  /** The user has chosen the color. */
  ownColor: boolean;
  visible: boolean;
}

export interface Task {
  id: number | null;
  listId: number;
  title: string;
  notes: string;
  dueDate: string | null;
  /** `HH:MM`, only with a date. */
  dueTime: string | null;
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
/** `byUser` is false when the window only came back to the front. */
export const syncNow = (byUser: boolean) => invoke("sync_now", { byUser });
export function watch(listener: (event: HubEvent) => void) {
  const channel = new Channel<HubEvent>();
  channel.onmessage = listener;
  return invoke("watch", { channel });
}
export const notices = () => invoke<Notice[]>("notices");
export const appSettings = () => invoke<AppSettings>("app_settings");
export const setAppSettings = (settings: AppSettings) =>
  invoke("set_app_settings", { settings });
/** What Android allows for new mail. On a computer everything is allowed. */
export interface Access {
  notifications: boolean;
  /** Saving battery does not delay the background checks. */
  battery: boolean;
}
export const backgroundAccess = (
  ask: "once" | "notifications" | "battery" | null = null,
) => invoke<Access>("background_access", { ask });
export const launchAtLogin = () => invoke<boolean>("launch_at_login");
export const setLaunchAtLogin = (enabled: boolean) =>
  invoke("set_launch_at_login", { enabled });
export const syncRuns = (limit: number) =>
  invoke<SyncRun[]>("sync_runs", { limit });

export const accounts = () => invoke<Account[]>("accounts");
export const accountSettings = (id: number) =>
  invoke<MailSettings>("account_settings", { id });
export const discoverMail = (kind: string, address: string) =>
  invoke<MailSettings>("discover_mail", { kind, address });
export const saveAccount = (account: AccountInput) =>
  invoke<AccountResult>("save_account", { account });
/** What is already on this device stays there while a service is off. */
export const switchServices = (id: number, on: Record<Service, boolean>) =>
  invoke("switch_services", { id, wanted: on });
/** Whether the client file from Google Cloud was imported. */
export const hasGoogleClient = () => invoke<boolean>("has_google_client");
export const importGoogleClient = (json: string) =>
  invoke("import_google_client", { json });
/** Adds an account, or signs in again to `id`. `null` means that it was cancelled. */
export const signInGoogle = (id: number | null, color: string) =>
  invoke<number | null>("sign_in_google", { id, color });
export const cancelSignIn = () => invoke("cancel_sign_in");
export const removeAccount = (id: number) => invoke("remove_account", { id });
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
/** Loads older mail from the servers. Returns how much came. */
export const loadOlder = (mailbox: string, accountId: number | null) =>
  invoke<number>("load_older", { mailbox, accountId });
/** Adds what the servers find to the local mail. Returns how much came. */
export const searchServers = (query: string) =>
  invoke<number>("search_servers", { query });
export const thread = (thread: ThreadRef, mailbox: string) =>
  invoke<Message[]>("thread", { thread, mailbox });
/** `width` makes the message fit a frame with that many pixels. */
export const messageFrame = (id: number, showImages: boolean, width?: number) =>
  invoke<MessageFrame>("message_frame", { id, showImages, width });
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
export const sendDraft = (id: number, delay: number) =>
  invoke("send_draft", { id, delay });
/** Makes a message in the outbox a draft again. False when it is too late. */
export const cancelSend = (id: number) =>
  invoke<boolean>("cancel_send", { id });
export const attachFile = (name: string, content: Uint8Array) =>
  invoke<Attachment>("attach_file", content, {
    headers: { name: encodeURIComponent(name) },
  });
export type FolderChange =
  | { kind: "create"; name: string }
  | { kind: "rename"; name: string; to: string }
  | { kind: "delete"; name: string };
/** Deletes the mail in the trash of an account for good. */
export const emptyTrash = (accountId: number) =>
  invoke("empty_trash", { accountId });
export const changeFolder = (accountId: number, change: FolderChange) =>
  invoke("change_folder", { accountId, change });
export const fetchMessage = (id: number) => invoke("fetch_message", { id });
export const saveAttachment = (message: number, index: number) =>
  invoke<string>("save_attachment", { message, index });
export const openAttachment = (message: number, index: number) =>
  invoke("open_attachment", { message, index });
export const trustImages = (address: string) =>
  invoke("trust_images", { address });
export const recipients = (text: string, limit: number) =>
  invoke<Recipient[]>("recipients", { text, limit });

export const calendars = () => invoke<Calendar[]>("calendars");
export const setCalendarVisible = (id: number, visible: boolean) =>
  invoke("set_calendar_visible", { id, visible });
/** `null` brings the original color back. */
export const setTaskListColor = (id: number, color: string | null) =>
  invoke("set_task_list_color", { id, color });
export const setCalendarColor = (id: number, color: string | null) =>
  invoke("set_calendar_color", { id, color });
/** What to do with a whole calendar, task list or contact list. The color is only for calendars. */
export type CollectionChange =
  | { kind: "create"; name: string; color: string | null }
  | { kind: "rename"; id: number; name: string }
  | { kind: "delete"; id: number };
export const changeCalendar = (accountId: number, change: CollectionChange) =>
  invoke("change_calendar", { accountId, change });
export const changeTaskList = (accountId: number, change: CollectionChange) =>
  invoke("change_task_list", { accountId, change });
/** Saves a calendar as an iCalendar file to the downloads and returns its path. */
export const exportCalendar = (id: number) =>
  invoke<string | null>("export_calendar", { id });
export interface Imported {
  added: number;
  /** What was there already, or cannot be used. */
  skipped: number;
}
/** Saves all settings and accounts, encrypted, to the downloads and returns the path. */
export const exportSettings = (password: string) =>
  invoke<string | null>("export_settings", { password });
export const importSettings = (file: string, password: string) =>
  invoke<Imported>("import_settings", { file, password });
/** Adds the events of an iCalendar file. Those that are there already are skipped. */
export const importCalendar = (id: number, text: string) =>
  invoke<Imported>("import_calendar", { id, text });
export const setTaskListVisible = (id: number, visible: boolean) =>
  invoke("set_task_list_visible", { id, visible });
/** Shows or hides all calendars of an account at once. */
export const setCalendarsVisible = (id: number, visible: boolean) =>
  invoke("set_calendars_visible", { id, visible });
export const events = (
  from: number,
  to: number,
  fromDate: string,
  toDate: string,
) => invoke<CalendarEvent[]>("events", { from, to, fromDate, toDate });
export const saveEvent = (event: CalendarEvent) =>
  invoke<number>("save_event", { event });
export const deleteEvent = (id: number) => invoke("delete_event", { id });
/** Saves a repeating event: all dates, or this one and the following. With `newRule` they get another rule. */
export const saveSeries = (
  event: CalendarEvent,
  following: boolean,
  newRule: boolean,
) => invoke<number>("save_series", { event, following, newRule });
/** Returns an id for `undoSeries`. */
export const deleteSeries = (id: number, following: boolean) =>
  invoke<number>("delete_series", { id, following });
/** Returns false when it is too late. */
export const undoSeries = (id: number) =>
  invoke<boolean>("undo_series", { id });

export const taskLists = () => invoke<TaskList[]>("task_lists");
export const tasks = () => invoke<Task[]>("tasks");
export const saveTask = (task: Task) => invoke<number>("save_task", { task });
export const deleteTask = (id: number) => invoke("delete_task", { id });

export const contactLists = () => invoke<ContactList[]>("contact_lists");
/** The contacts of all visible lists. */
export const contacts = () => invoke<Contact[]>("contacts");
export const setContactListVisible = (id: number, visible: boolean) =>
  invoke("set_contact_list_visible", { id, visible });
export const saveContact = (contact: Contact) =>
  invoke<number>("save_contact", { contact });
export const deleteContact = (id: number) => invoke("delete_contact", { id });
export const changeContactList = (
  accountId: number,
  change: CollectionChange,
) => invoke("change_contact_list", { accountId, change });
/** Saves a list, or all contacts of an account, as vCards and returns the path of the file. */
export const exportContacts = (accountId: number, listId: number | null) =>
  invoke<string | null>("export_contacts", { accountId, listId });
/** Adds the contacts of a vCard file. Those that are there already are skipped. */
export const importContacts = (listId: number, text: string) =>
  invoke<Imported>("import_contacts", {
    listId,
    text,
  });
