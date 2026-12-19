package com.voiscrption.app

/** Calls into Voiscription's Rust core (src-tauri/src/phone.rs), which is already loaded by the activity. */
object Native {
  /** Starts or stops voice typing. */
  @JvmStatic external fun toggle()

  /** The browser opened the app's own link after a sign-in. */
  @JvmStatic external fun link(url: String)
}
