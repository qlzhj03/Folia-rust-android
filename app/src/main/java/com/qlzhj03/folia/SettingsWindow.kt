package com.qlzhj03.folia

import android.os.Build
import android.view.HapticFeedbackConstants
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderState
import androidx.activity.compose.BackHandler
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.sp
import androidx.compose.ui.unit.dp
import com.qlzhj03.folia.bridge.FoliaBridge
import com.qlzhj03.folia.spatial.sceneInk
import java.util.Locale
import kotlin.math.roundToInt

/** Settings typography and spacing are independent of the spatial scene's small atlas labels. */
@Composable
internal fun SettingsContents(bridge: FoliaBridge, dark: Boolean, interactive: Boolean) {
    SettingsBody(bridge,dark,interactive)
}

@Composable
private fun SettingsBody(bridge: FoliaBridge,dark: Boolean,interactive: Boolean) {
    val app=FoliaApp.from(LocalContext.current)
    val engine=app.audioEffects
    val settings=engine.settings
    val prefs=settings.value
    var section by remember {mutableStateOf("sound")}
    val sections=listOf("sound" to tr("android.sound"),"playback" to tr("android.playback"),"appearance" to tr("android.appearance"),"advanced" to tr("android.advanced"),"about" to tr("android.about"))
    var menu by remember {mutableStateOf<String?>(null)}
    LaunchedEffect(interactive) {if(!interactive) menu=null}
    BackHandler(menu!=null){menu=null}
    var quality by remember {mutableStateOf(bridge.audioQuality())}
    val qualities=listOf("standard" to tr("android.qualityStandard"),"high" to tr("android.qualityHigh"),"ultra" to tr("android.qualityUltra"),"lossless" to tr("android.qualityLossless"),"hires" to tr("android.qualityHires"))
    var language by remember {mutableStateOf(bridge.languagePreference())}
    val languages=listOf("system" to tr("android.followSystem"),"zh-CN" to "简体中文","zh-TW" to "繁體中文","en" to "English")
    val ink=sceneInk(dark)
    val accent=MaterialTheme.colorScheme.primary
    Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.spacedBy(12.dp),verticalAlignment=Alignment.Top) {
        Column(Modifier.width(72.dp),verticalArrangement=Arrangement.spacedBy(6.dp)) {
            sections.forEach {(id,label)->
                val active=section==id
                val source=remember(id) {MutableInteractionSource()}
                Box(Modifier.fillMaxWidth().height(44.dp)
                    .background(if(active) accent.copy(alpha=.13f) else Color.Transparent,RoundedCornerShape(14.dp))
                    .semantics {selected=active;contentDescription=label}
                    .clickable(interactionSource=source,indication=null,role=Role.Tab) {
                        if(section!=id) {section=id;menu=null}
                    }.padding(horizontal=4.dp),contentAlignment=Alignment.Center) {
                    WindowText(label,if(active) accent else ink.copy(alpha=.62f),14,
                        if(active) FontWeight.SemiBold else FontWeight.Medium,lineHeight=20,
                        maxLines=1,softWrap=false,overflow=TextOverflow.Ellipsis)
                }
            }
        }
        Column(Modifier.weight(1f)) {
            when(section) {
                "sound" -> WindowGroup(null,dark) {
                    SettingsToggle(tr("android.bassBoost"),tr("android.bassBoostDesc"),prefs.enabled,dark) {
                        settings.update(settings.value.copy(enabled=it))
                    }
                    SettingsToggle(tr("android.smartStrength"),tr("android.smartStrengthDesc"),prefs.smart,dark) {
                        settings.update(settings.value.copy(smart=it))
                    }
                    SettingsAdjustment(
                        title=tr("android.boostStrength"),display=if(prefs.smart) tr("android.auto") else String.format(Locale.ROOT,"%.1f",prefs.strength),
                        value=prefs.strength/30f,range=30f,enabled=!prefs.smart,dark=dark,
                        start="0",end="30",
                    ) {settings.update(settings.value.copy(strength=it*30f))}
                }
                "playback" -> WindowGroup(null,dark) {
                    SettingsDropdown(tr("android.onlineQuality"),quality,qualities,dark,menu=="quality"&&interactive,
                        onOpen={menu="quality"},onDismiss={menu=null}) {id->
                        if(id!=quality) {bridge.setAudioQuality(id);quality=id}
                        menu=null
                    }
                }
                "appearance" -> WindowGroup(null,dark) {
                    SettingsToggle("HDR",null,app.displaySettings.hdrEnabled,dark,app.displaySettings::setHdr)
                    SettingsToggle(tr("android.centerMusicBar"),tr("android.centerMusicBarDesc"),app.displaySettings.centerMusicBarEnabled,dark,app.displaySettings::setCenterMusicBar)
                    SettingsToggle(tr("android.tapToHideControls"),tr("android.tapToHideControlsDesc"),app.displaySettings.lyricsTapToHideEnabled,dark,app.displaySettings::setLyricsTapToHide)
                    SettingsToggle(tr("android.autoHideLyricsControls"),tr("android.autoHideLyricsControlsDesc"),app.displaySettings.lyricsAutoHideEnabled,dark,app.displaySettings::setLyricsAutoHide)
                    AnimatedVisibility(
                        visible = app.displaySettings.lyricsAutoHideEnabled,
                        enter = expandVertically(tween(130, easing = FastOutSlowInEasing)) + fadeIn(tween(110)),
                        exit = shrinkVertically(tween(110, easing = FastOutSlowInEasing)) + fadeOut(tween(80)),
                    ) {
                        SettingsDetentSlider(
                            title = tr("android.autoHideDelay"),
                            value = app.displaySettings.lyricsAutoHideSeconds.coerceIn(2, 10),
                            min = 2,
                            max = 10,
                            unit = tr("android.seconds"),
                            dark = dark,
                            onValueChange = app.displaySettings::setLyricsAutoHideDelay,
                        )
                    }
                    AppearanceChoices(app.displaySettings)
                    SettingsDropdown(tr("android.interfaceLanguage"),language,languages,dark,menu=="language"&&interactive,
                        onOpen={menu="language"},onDismiss={menu=null}) {id->
                        if(id!=language) {bridge.setLanguagePreference(id);rememberLanguagePreference(app,id);language=id;engine.appearanceChanged()}
                        menu=null
                    }
                }
                "advanced" -> AdvancedSettingsSection(
                    updater = app.updateManager,
                    dark = dark,
                    interactive = interactive,
                )
                else -> AboutSettingsSection(
                    updater = app.updateManager,
                    dark = dark,
                    interactive = interactive,
                    channelMenuOpen = menu == "update_channel",
                    onOpenChannelMenu = { menu = "update_channel" },
                    onDismissChannelMenu = { menu = null },
                    sourceMenuOpen = menu == "update_source",
                    onOpenSourceMenu = { menu = "update_source" },
                    onDismissSourceMenu = { menu = null },
                )
            }
        }
    }
}

@Composable
internal fun WindowGroup(title: String?,dark: Boolean,content: @Composable ColumnScope.()->Unit) {
    val ink=sceneInk(dark)
    Column(Modifier.fillMaxWidth(),verticalArrangement=Arrangement.spacedBy(9.dp)) {
        if(!title.isNullOrEmpty()) BasicText(title,Modifier.padding(start=3.dp),style=TextStyle(
            color=ink.copy(alpha=.58f),fontSize=12.sp,lineHeight=18.sp,fontWeight=FontWeight.SemiBold,letterSpacing=1.sp))
        Column(Modifier.fillMaxWidth()
            .background(MaterialTheme.colorScheme.onSurface.copy(alpha=.045f),RoundedCornerShape(20.dp))
            .padding(horizontal=16.dp,vertical=8.dp),content=content)
    }
}

@Composable
private fun SettingsToggle(title: String,detail: String?,checked: Boolean,dark: Boolean,change: (Boolean)->Unit) {
    val ink=sceneInk(dark)
    Row(Modifier.fillMaxWidth().heightIn(min=64.dp),verticalAlignment=Alignment.CenterVertically,horizontalArrangement=Arrangement.spacedBy(12.dp)) {
        Column(Modifier.weight(1f).padding(vertical=10.dp),verticalArrangement=Arrangement.spacedBy(3.dp)) {
            WindowText(title,ink,15,FontWeight.Medium,lineHeight=22)
            if(detail!=null) WindowText(detail,ink.copy(alpha=.55f),12,lineHeight=18)
        }
        Switch(checked=checked,onCheckedChange=change,modifier=Modifier.semantics {contentDescription=title})
    }
}

@Composable
internal fun SettingsDropdownRow(title: String,value: String,options: List<Pair<String,String>>,dark: Boolean,
    expanded: Boolean,onOpen: ()->Unit,onDismiss: ()->Unit,onSelect: (String)->Unit) {
    SettingsDropdown(title,value,options,dark,expanded,onOpen,onDismiss,onSelect)
}

@Composable
private fun SettingsDropdown(title: String,value: String,options: List<Pair<String,String>>,dark: Boolean,
    expanded: Boolean,onOpen: ()->Unit,onDismiss: ()->Unit,onSelect: (String)->Unit) {
    val ink=sceneInk(dark)
    val accent=MaterialTheme.colorScheme.primary
    val selected=options.firstOrNull {it.first==value}?.second?:value
    val interaction=remember {MutableInteractionSource()}
    val chevronRotation by animateFloatAsState(
        targetValue = if (expanded) 180f else 0f,
        animationSpec = tween(150, easing = FastOutSlowInEasing),
        label = "dropdownChevron",
    )
    val dropdownDescription=tr("android.dropdownContentDesc", "title" to title, "value" to selected)
    val dropdownState=tr(if(expanded) "android.expanded" else "android.collapsed")
    Column(Modifier.fillMaxWidth()) {
        Row(Modifier.fillMaxWidth().heightIn(min=64.dp).semantics(mergeDescendants=true) {
            contentDescription=dropdownDescription;stateDescription=dropdownState
        }.clickable(interactionSource=interaction,indication=null,role=Role.DropdownList) {
            if(expanded) onDismiss() else onOpen()
        },verticalAlignment=Alignment.CenterVertically,horizontalArrangement=Arrangement.spacedBy(8.dp)) {
            Column(Modifier.weight(1f).padding(vertical=10.dp),verticalArrangement=Arrangement.spacedBy(3.dp)) {
                WindowText(title,ink,15,FontWeight.Medium,lineHeight=22)
                WindowText(selected,ink.copy(alpha=.58f),13,lineHeight=19)
            }
            Canvas(Modifier.size(44.dp).graphicsLayer { rotationZ = chevronRotation }) {
                val cx=size.width/2;val cy=size.height/2
                drawLine(ink.copy(alpha=.6f),Offset(cx-4.dp.toPx(),cy-2.dp.toPx()),Offset(cx,cy+2.dp.toPx()),1.7.dp.toPx(),StrokeCap.Round)
                drawLine(ink.copy(alpha=.6f),Offset(cx,cy+2.dp.toPx()),Offset(cx+4.dp.toPx(),cy-2.dp.toPx()),1.7.dp.toPx(),StrokeCap.Round)
            }
        }
        AnimatedVisibility(
            visible = expanded,
            enter = expandVertically(tween(120, easing = FastOutSlowInEasing)) + fadeIn(tween(100)),
            exit = shrinkVertically(tween(100, easing = FastOutSlowInEasing)) + fadeOut(tween(80)),
        ) {
            Column(Modifier.fillMaxWidth().padding(bottom=8.dp)) {
                options.forEach {(id,label)->
                    val source=remember(id){MutableInteractionSource()}
                    Row(Modifier.fillMaxWidth().heightIn(min=48.dp)
                        .background(if(id==value) accent.copy(alpha=.10f) else Color.Transparent,RoundedCornerShape(12.dp))
                        .semantics {this.selected=id==value}
                        .clickable(interactionSource=source,indication=null,role=Role.RadioButton){onSelect(id)}
                        .padding(horizontal=12.dp,vertical=10.dp),verticalAlignment=Alignment.CenterVertically) {
                        WindowText(label,if(id==value) accent else ink,14,if(id==value) FontWeight.SemiBold else FontWeight.Normal,lineHeight=21,modifier=Modifier.weight(1f))
                        if(id==value) Canvas(Modifier.size(18.dp)) {
                            drawLine(accent,Offset(size.width*.18f,size.height*.5f),Offset(size.width*.42f,size.height*.72f),1.8.dp.toPx(),StrokeCap.Round)
                            drawLine(accent,Offset(size.width*.42f,size.height*.72f),Offset(size.width*.84f,size.height*.25f),1.8.dp.toPx(),StrokeCap.Round)
                        }
                    }
                }
            }
        }
    }
}

/** Tactile segmented bar with per-step detent dots and haptic ticks on each crossed step. */
@Composable
private fun SettingsDetentSlider(
    title: String,
    value: Int,
    min: Int,
    max: Int,
    unit: String,
    dark: Boolean,
    onValueChange: (Int) -> Unit,
) {
    val ink = sceneInk(dark)
    val accent = MaterialTheme.colorScheme.primary
    val view = LocalView.current
    val span = (max - min).coerceAtLeast(1)
    var dragging by remember { mutableStateOf(false) }
    val currentValue by rememberUpdatedState(value.coerceIn(min, max))
    val currentChange by rememberUpdatedState(onValueChange)
    val fraction by animateFloatAsState(
        targetValue = (currentValue - min).toFloat() / span.toFloat(),
        animationSpec = spring(dampingRatio = 0.78f, stiffness = Spring.StiffnessMedium),
        label = "detentSliderPos",
    )
    val thumbScale by animateFloatAsState(
        targetValue = if (dragging) 1.18f else 1f,
        animationSpec = spring(dampingRatio = 0.72f, stiffness = Spring.StiffnessMedium),
        label = "detentThumbScale",
    )
    fun tickHaptic() {
        val code = if (Build.VERSION.SDK_INT >= 34) HapticFeedbackConstants.SEGMENT_TICK
            else HapticFeedbackConstants.CLOCK_TICK
        view.performHapticFeedback(code)
    }
    fun updateFromX(x: Float, width: Float, pad: Float) {
        val usable = (width - pad * 2f).coerceAtLeast(1f)
        val raw = ((x - pad) / usable).coerceIn(0f, 1f)
        val next = (min + (raw * span).roundToInt()).coerceIn(min, max)
        if (next != currentValue) {
            tickHaptic()
            currentChange(next)
        }
    }
    Column(Modifier.fillMaxWidth().padding(top = 6.dp, bottom = 10.dp)) {
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            WindowText(title, ink, 14, FontWeight.Medium, lineHeight = 20)
            WindowText("$currentValue $unit", accent, 14, FontWeight.SemiBold, lineHeight = 20)
        }
        Spacer(Modifier.height(6.dp))
        val sliderDescription=tr("android.sliderContentDesc", "title" to title, "value" to currentValue.toString(), "unit" to unit)
        Box(
            Modifier
                .fillMaxWidth()
                .height(34.dp)
                .semantics { contentDescription = sliderDescription }
                .pointerInput(min, max) {
                    detectTapGestures { offset ->
                        updateFromX(offset.x, size.width.toFloat(), 12.dp.toPx())
                    }
                }
                .pointerInput(min, max) {
                    detectHorizontalDragGestures(
                        onDragStart = { offset ->
                            dragging = true
                            updateFromX(offset.x, size.width.toFloat(), 12.dp.toPx())
                        },
                        onDragEnd = { dragging = false },
                        onDragCancel = { dragging = false },
                        onHorizontalDrag = { change, _ ->
                            change.consume()
                            updateFromX(change.position.x, size.width.toFloat(), 12.dp.toPx())
                        },
                    )
                },
        ) {
            Canvas(Modifier.fillMaxSize()) {
                val pad = 12.dp.toPx()
                val cy = size.height / 2f
                val trackW = (size.width - pad * 2f).coerceAtLeast(1f)
                val thumbX = pad + trackW * fraction
                val trackH = 6.dp.toPx()
                // Base track
                drawLine(
                    color = ink.copy(alpha = 0.14f),
                    start = Offset(pad, cy),
                    end = Offset(pad + trackW, cy),
                    strokeWidth = trackH,
                    cap = StrokeCap.Round,
                )
                // Active filled track
                drawLine(
                    color = accent.copy(alpha = 0.85f),
                    start = Offset(pad, cy),
                    end = Offset(thumbX, cy),
                    strokeWidth = trackH,
                    cap = StrokeCap.Round,
                )
                // Discrete per-second detent dots
                val dotRadius = 2.dp.toPx()
                for (step in 0..span) {
                    val f = step.toFloat() / span.toFloat()
                    val x = pad + trackW * f
                    val passed = x <= thumbX + 1f
                    drawCircle(
                        color = if (passed) Color.White.copy(alpha = 0.85f) else ink.copy(alpha = 0.36f),
                        radius = dotRadius,
                        center = Offset(x, cy),
                    )
                }
                // Tactile thumb
                val r = 9.5.dp.toPx() * thumbScale
                drawCircle(
                    color = Color.Black.copy(alpha = if (dark) 0.32f else 0.14f),
                    radius = r + 1.5.dp.toPx(),
                    center = Offset(thumbX, cy + 1.dp.toPx()),
                )
                drawCircle(
                    color = Color.White,
                    radius = r,
                    center = Offset(thumbX, cy),
                )
                drawCircle(
                    color = accent,
                    radius = r * 0.45f,
                    center = Offset(thumbX, cy),
                )
            }
        }
        Row(Modifier.fillMaxWidth().padding(horizontal = 2.dp), horizontalArrangement = Arrangement.SpaceBetween) {
            WindowText("$min $unit", ink.copy(alpha = 0.48f), 11, lineHeight = 16)
            WindowText("$max $unit", ink.copy(alpha = 0.48f), 11, lineHeight = 16)
        }
    }
}

@Composable
private fun SettingsAdjustment(title: String,display: String,value: Float,range: Float,enabled: Boolean,
    dark: Boolean,start: String,end: String,change: (Float)->Unit) {
    val ink=sceneInk(dark)
    val opacity=if(enabled) 1f else .42f
    // The thumb keeps its own position while dragged; the settings' value is written back after each move.
    val state=remember(range) { SliderState((value*range).coerceIn(0f,range),0,0f..range) }
    LaunchedEffect(value,range) { state.value=(value*range).coerceIn(0f,range) }
    Column(Modifier.fillMaxWidth().padding(top=13.dp,bottom=9.dp)) {
        Row(Modifier.fillMaxWidth(),verticalAlignment=Alignment.CenterVertically,horizontalArrangement=Arrangement.SpaceBetween) {
            WindowText(title,ink.copy(alpha=opacity),14,FontWeight.Medium,lineHeight=22,modifier=Modifier.weight(1f))
            WindowText(display,ink.copy(alpha=opacity),20,FontWeight.Medium,lineHeight=26)
        }
        Slider(state=state,onValueChange={change(it/range)},enabled=enabled,
            modifier=Modifier.fillMaxWidth().semantics {contentDescription=title})
        Row(Modifier.fillMaxWidth(),horizontalArrangement=Arrangement.SpaceBetween) {
            WindowText(start,ink.copy(alpha=.45f*opacity),11,lineHeight=16)
            WindowText(end,ink.copy(alpha=.45f*opacity),11,lineHeight=16)
        }
    }
}

@Composable
internal fun WindowText(text: String,color: Color,size: Int,weight: FontWeight=FontWeight.Normal,
    lineHeight: Int=size+6,modifier: Modifier=Modifier,
    maxLines: Int=Int.MAX_VALUE,softWrap: Boolean=true,overflow: TextOverflow=TextOverflow.Clip) {
    BasicText(text,modifier,style=TextStyle(color=color,fontFamily=FontFamily.Default,fontSize=size.sp,
        lineHeight=lineHeight.sp,fontWeight=weight,letterSpacing=0.sp,fontFeatureSettings="tnum"),
        maxLines=maxLines,softWrap=softWrap,overflow=overflow)
}
