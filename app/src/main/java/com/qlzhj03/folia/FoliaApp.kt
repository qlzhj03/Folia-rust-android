// Process entry: Android context first, then the Rust bridge kept for the process lifetime.
package com.qlzhj03.folia

import android.app.Application
import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.util.Log
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import com.qlzhj03.folia.bridge.FoliaBridge
import com.qlzhj03.folia.bridge.PrefetchMode
import java.util.Locale

class FoliaApp : Application() {
    lateinit var bridge: FoliaBridge
        private set

    internal var appearanceVersion by mutableIntStateOf(0)

    internal var homeTab by mutableStateOf("playlists")
        private set

    internal var localScanSheetOpen by mutableStateOf(false)

    internal var libraryRevision by mutableIntStateOf(0)

    internal var renamingTrack by mutableStateOf<com.qlzhj03.folia.bridge.LibraryTrack?>(null)

    internal fun selectHomeTab(tab: String) {
        if (homeTab != tab) {
            homeTab = tab
        }
        if (::bridge.isInitialized) {
            bestEffort { bridge.setHomeTab(tab) }
        }
    }

    internal lateinit var displaySettings: DisplaySettings
        private set

    internal lateinit var audioEffects: com.qlzhj03.folia.audio.AudioEffects
        private set

    internal lateinit var updateManager: UpdateManager
        private set

    private var lastPrefetchMode: PrefetchMode? = null

    override fun onCreate() {
        super.onCreate()
        if (CrashReporter.isCrashProcess(this)) return
        displaySettings=DisplaySettings(this)
        AndroidContext.nativeInit(this)
        bridge = FoliaBridge.initialize(filesDir.absolutePath, cacheDir.absolutePath)
        CrashReporter.installJvmCrashHandler(this)
        CrashReporter.checkPendingNativeCrash(this)
        homeTab = runCatching { bridge.homeTab() }.getOrDefault("playlists")
        bridge.setSystemLocale(Locale.getDefault().toLanguageTag())
        rememberLanguagePreference(this, bridge.languagePreference())
        audioEffects=com.qlzhj03.folia.audio.AudioEffects(this,bridge) {appearanceVersion++}
        updateManager = UpdateManager(this, bridge).apply {
            cleanupOnStartup()
            maybeAutoCheckOnStartup()
        }
        observeNetworkPrefetch()
    }

    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        if (::bridge.isInitialized && shouldTrimSceneMemory(level)) {
            bridge.trimMemory()
            com.qlzhj03.folia.spatial.DailySpatialCovers.trimShared()
        }
    }

    private fun observeNetworkPrefetch() {
        val manager = getSystemService(ConnectivityManager::class.java) ?: return
        fun publish(capabilities: NetworkCapabilities?) {
            val mode = when {
                manager.restrictBackgroundStatus == ConnectivityManager.RESTRICT_BACKGROUND_STATUS_ENABLED ->
                    PrefetchMode.OFF
                capabilities == null || capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) ->
                    PrefetchMode.FULL
                else -> PrefetchMode.METERED
            }
            if (mode != lastPrefetchMode) {
                lastPrefetchMode = mode
                bridge.setPrefetchMode(mode)
            }
        }
        runCatching {
            publish(manager.getNetworkCapabilities(manager.activeNetwork))
            manager.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
                override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) {
                    publish(capabilities)
                }

                override fun onLost(network: Network) {
                    publish(manager.getNetworkCapabilities(manager.activeNetwork))
                }
            })
        }.onFailure { Log.w("Folia", "network prefetch observer unavailable", it) }
    }

    companion object {
        fun from(context: Context): FoliaApp = context.applicationContext as FoliaApp
    }
}

fun FoliaBridge.t(key: String): String = label(key)

fun FoliaBridge.tf(key: String, vararg args: Pair<String, String>): String {
    var text = label(key)
    for ((name, value) in args) text = text.replace("{{$name}}", value)
    return text
}

internal const val ERROR_KEY_PREFIX = "\u0000"

/** Localized text that recomposes whenever the interface language changes. */
@Composable
internal fun tr(key: String, vararg args: Pair<String, String>): String {
    val app = FoliaApp.from(LocalContext.current)
    app.appearanceVersion
    return if (args.isEmpty()) app.bridge.t(key) else app.bridge.tf(key, *args)
}

/** Resolves cache-safe error placeholders while keeping external error text unchanged. */
@Composable
internal fun localizedMessage(message: String): String {
    return if (message.startsWith(ERROR_KEY_PREFIX)) tr(message.substring(1)) else message
}

private const val LOCALE_PREFS = "folia-locale"
private const val KEY_LANGUAGE_PREFERENCE = "language_preference"

internal fun rememberLanguagePreference(context: Context, preference: String) {
    context.getSharedPreferences(LOCALE_PREFS, Context.MODE_PRIVATE)
        .edit().putString(KEY_LANGUAGE_PREFERENCE, preference).apply()
}

internal fun crashLanguageTag(context: Context): String {
    val preference = context.getSharedPreferences(LOCALE_PREFS, Context.MODE_PRIVATE)
        .getString(KEY_LANGUAGE_PREFERENCE, "system")
    return if (preference.isNullOrEmpty() || preference == "system") {
        Locale.getDefault().toLanguageTag()
    } else {
        preference
    }
}
