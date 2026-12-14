// Account, sync and update commands. The page never sees a token; the work is done in Rust (src-tauri/src/cloud).
import { invoke } from "@tauri-apps/api/core";

export type SignInProvider = "google" | "github" | "discord" | "spotify";

export const PROVIDERS: Array<{ id: SignInProvider; label: string }> = [
  { id: "google", label: "Google" },
  { id: "github", label: "GitHub" },
  { id: "discord", label: "Discord" },
  { id: "spotify", label: "Spotify" },
];

/** The sign-in services that do not open the account yet. A connected one is not offered again. */
export function unconnected(identities: Array<{ provider: string }>): typeof PROVIDERS {
  return PROVIDERS.filter((p) => !identities.some((i) => i.provider === p.id));
}

export function providerLabel(id: string): string {
  return PROVIDERS.find((p) => p.id === id)?.label ?? (id === "email" ? "Email and password" : id);
}

export interface Identity {
  id: string;
  provider: string;
  email: string;
}

export interface CloudStatus {
  signedIn: boolean;
  email: string;
  identities: Identity[];
  twoStep: boolean;
  /** The 6 digits of the authenticator app are still missing. */
  needsCode: boolean;
  /** The link of a password mail was opened. */
  recovery: boolean;
  offline: boolean;
  connecting: boolean;
  sync: {
    enabled: boolean;
    running: boolean;
    lastSync: string | null;
    error: string | null;
    /** This PC holds data of a different account. */
    otherAccount: boolean;
  };
}

export interface AccountSummary {
  transcripts: number;
  recordings: number;
  translations: number;
  words: number;
  newest: string | null;
  settings: boolean;
}

export type ConnectResult =
  | { step: "already" }
  | { step: "connected" }
  | { step: "code" }
  | { step: "choose"; mine: AccountSummary; theirs: AccountSummary; theirEmail: string };

export interface Enrolment {
  factorId: string;
  qr: string;
  secret: string;
}

export interface UpdateStatus {
  current: string;
  available: { version: string; url: string } | null;
  snoozed: boolean;
}

/** What bringing an account's data back did (see `restore` in the Rust service). */
export type Restored = "restored" | "nothing" | "kept" | "choose" | "later";

/** The message for the person after signing in, or null when nothing needs to be said. */
export function restoredNotice(r: Restored): string | null {
  if (r === "restored") return "Your data and settings are back on this PC. Sync is on; you can turn it off under Account Management.";
  if (r === "choose") return "This PC holds data of another account. Open Account Management to choose what happens to it.";
  return null;
}

/** What to tell the person after the confirmation mail was sent. */
export const CONFIRM_MAIL_NOTICE = "We sent you a mail. Open its link on any device, then come back here and sign in with your email and password.";
/** What to tell the person after the password mail was requested. */
export const PASSWORD_MAIL_NOTICE =
  "If that address has an account, a mail is on its way. Open its link on any device, choose a new password on the page that opens, then sign in here with it.";

export const cloud = {
  status: () => invoke<CloudStatus>("cloud_status"),
  signIn: (email: string, password: string) => invoke<void>("cloud_sign_in", { email, password }),
  /** True: a confirmation mail was sent. */
  signUp: (email: string, password: string) => invoke<boolean>("cloud_sign_up", { email, password }),
  providerSignIn: (provider: SignInProvider) => invoke<void>("cloud_provider_sign_in", { provider }),
  cancel: () => invoke<void>("cloud_cancel"),
  forgotPassword: (email: string) => invoke<void>("cloud_forgot_password", { email }),
  setPassword: (password: string) => invoke<void>("cloud_set_password", { password }),
  /** After a sign-in: an account that already holds data brings it, and its settings, to this PC. */
  restore: () => invoke<Restored>("cloud_restore"),
  signOut: () => invoke<void>("cloud_sign_out"),
  enterCode: (code: string) => invoke<void>("cloud_enter_code", { code }),
  startTwoStep: () => invoke<Enrolment>("cloud_start_two_step"),
  confirmTwoStep: (factorId: string, code: string) => invoke<void>("cloud_confirm_two_step", { factorId, code }),
  stopTwoStep: (code: string) => invoke<void>("cloud_stop_two_step", { code }),
  /** False: this PC has another account's data; call again with a choice. */
  enableSync: (choice: "combine" | "replace" | null) => invoke<boolean>("cloud_enable_sync", { choice }),
  disableSync: () => invoke<void>("cloud_disable_sync"),
  syncNow: () => invoke<void>("cloud_sync_now"),
  connectProvider: (provider: SignInProvider) => invoke<ConnectResult>("cloud_connect_provider", { provider }),
  connectEmail: (email: string, password: string) => invoke<ConnectResult>("cloud_connect_email", { email, password }),
  connectCode: (code: string) => invoke<ConnectResult>("cloud_connect_code", { code }),
  connectChoose: (keep: "mine" | "theirs") => invoke<string>("cloud_connect_choose", { keep }),
  connectCancel: () => invoke<void>("cloud_connect_cancel"),
  disconnect: (identityId: string) => invoke<void>("cloud_disconnect", { identityId }),
  download: () => invoke<string>("cloud_download"),
  deleteData: () => invoke<void>("cloud_delete_data"),
  deleteAccount: () => invoke<void>("cloud_delete_account"),
  updateStatus: () => invoke<UpdateStatus>("update_status"),
  checkUpdate: () => invoke<UpdateStatus>("check_update"),
  installUpdate: () => invoke<void>("install_update"),
  remindLater: () => invoke<void>("remind_update_later"),
  openUpdatePage: () => invoke<void>("open_update_page"),
};
