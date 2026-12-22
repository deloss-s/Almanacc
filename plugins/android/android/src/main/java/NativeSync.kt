package io.github.deloss_s.almanacc.background

/** Entry point into the Rust core. It needs no Activity and no WebView. */
internal object NativeSync {
    init {
        System.loadLibrary("almanacc_lib")
    }

    /** Must come before everything else that needs passwords. */
    @JvmStatic
    external fun provideSecrets(store: SecretStore)

    /** Syncs all accounts and returns the number of new messages. Throws when sync fails. */
    @JvmStatic
    external fun run(dataDirectory: String): Long
}
