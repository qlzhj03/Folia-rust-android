package com.qlzhj03.folia.audio

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Build
import android.os.SystemClock
import androidx.compose.runtime.*
import com.qlzhj03.folia.bestEffort
import com.qlzhj03.folia.t
import com.qlzhj03.folia.tf
import com.qlzhj03.folia.bridge.FoliaBridge
import kotlinx.coroutines.*

/** Process lifetime owner, independent of settings windows and media notification lifecycle. */
internal class AudioEffects(context: Context,private val bridge: FoliaBridge,val appearanceChanged: ()->Unit) {
    private val appContext=context.applicationContext
    val settings=BassSettings(context)
    private var statusKey by mutableStateOf("android.audioWaiting")
    private var statusArgs by mutableStateOf<Array<Pair<String, String>>>(emptyArray())
    val status: String
        get() {
            val app=com.qlzhj03.folia.FoliaApp.from(appContext)
            app.appearanceVersion
            return if (statusArgs.isEmpty()) app.bridge.t(statusKey) else app.bridge.tf(statusKey, *statusArgs)
        }

    private fun setStatus(key: String, vararg args: Pair<String, String>) {
        if(statusKey==key && statusArgs.contentEquals(args)) return
        statusKey=key
        statusArgs=arrayOf(*args)
    }
    var speaker by mutableStateOf(false)
        private set
    private val manager=context.getSystemService(AudioManager::class.java)
    private val scope=CoroutineScope(SupervisorJob()+Dispatchers.IO)
    @Volatile private var effect: HeadroomEffect?=null
    @Volatile private var lastMuted: Boolean?=null
    private fun syncSystemMute() {
        val streamVol=manager.getStreamVolume(AudioManager.STREAM_MUSIC)
        val muted=streamVol<=0 || manager.isStreamMute(AudioManager.STREAM_MUSIC)
        if(lastMuted!=muted) {
            lastMuted=muted
            bridge.setSystemMuted(muted)
        }
    }
    init {
        syncSystemMute()
        // React immediately to hardware volume keys so muting to 0 never leaks through vendor +55 dB DP.
        bestEffort {
            val receiver=object: BroadcastReceiver() {
                override fun onReceive(ctx: Context?,intent: Intent?) { syncSystemMute() }
            }
            val filter=IntentFilter("android.media.VOLUME_CHANGED_ACTION").apply {
                addAction("android.media.STREAM_MUTE_CHANGED_ACTION")
            }
            if(Build.VERSION.SDK_INT>=33) context.registerReceiver(receiver,filter,Context.RECEIVER_EXPORTED)
            else context.registerReceiver(receiver,filter)
        }
        scope.launch {
        var token=0L;var device=0;var nextAttempt=0L;var attempts=0;var lastVerify=0L
        var previous: Triple<Boolean,Float,Pair<Float,Float>>?=null
        while(isActive) {
            try {
                syncSystemMute()
                val output=bridge.audioOutput()
                if(output.token!=token) {
                    bridge.setAudioHeadroomReady(token,false)
                    val old=effect;effect=null;old?.close();token=output.token;attempts=0;nextAttempt=0L;device=output.device
                }
                val now=SystemClock.uptimeMillis()
                if(output.device!=device){device=output.device;lastVerify=0L;nextAttempt=0L;attempts=0;bridge.setAudioHeadroomReady(token,false)}
                val devices=manager.getDevices(AudioManager.GET_DEVICES_OUTPUTS)
                // Use the actual AAudio output ID. Unknown routing never enables speaker bass.
                val route=devices.firstOrNull {it.id==output.device}
                speaker=route?.type==AudioDeviceInfo.TYPE_BUILTIN_SPEAKER
                val volume=manager.getStreamVolume(AudioManager.STREAM_MUSIC).toFloat()/manager.getStreamMaxVolume(AudioManager.STREAM_MUSIC).coerceAtLeast(1)
                val knobs=Triple(settings.value.enabled&&speaker&&Build.VERSION.SDK_INT>=28,settings.strength(volume),settings.cutoffs())
                if(knobs!=previous){bridge.setBassProcessing(knobs.first,knobs.second,knobs.third.first,knobs.third.second);previous=knobs}
                when {
                    token==0L -> setStatus("android.audioWaiting")
                    output.error!=0 -> {bridge.setAudioHeadroomReady(token,false);setStatus("android.audioOutputInterrupted", "error" to output.error.toString())}
                    Build.VERSION.SDK_INT<28 || output.session<=0 -> setStatus("android.audioNoDynamicsProcessing")
                    else -> {
                        if(effect==null&&now>=nextAttempt) {
                            try {
                                val created=HeadroomEffect.open(output.session);effect=created
                                created.effect.setControlStatusListener { _,control -> if(!control&&effect===created) bridge.setAudioHeadroomReady(token,false) }
                                created.effect.setEnableStatusListener { _,enabled -> if(!enabled&&effect===created) bridge.setAudioHeadroomReady(token,false) }
                                lastVerify=0L;attempts=0
                            } catch(error: Exception) {
                                attempts++;nextAttempt=now+(250L shl attempts.coerceAtMost(4));setStatus("android.audioInitFailed")
                            }
                        }
                        val owned=effect
                        if(owned!=null&&(lastVerify==0L||now-lastVerify>=500L||!output.ready)) {
                            if(owned.verify()){bridge.setAudioHeadroomReady(token,true);setStatus(if(speaker) "android.audioHeadroomActive" else "android.audioHeadroomActiveExternal")}
                            else{bridge.setAudioHeadroomReady(token,false);effect=null;owned.close();nextAttempt=now+500;setStatus("android.audioRebinding")}
                            lastVerify=now
                        }
                    }
                }
            } catch(error: Exception){setStatus("android.audioRouteError");bridge.setAudioHeadroomReady(token,false)}
            delay(100)
        }
    }}
}
