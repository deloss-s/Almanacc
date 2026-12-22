package io.github.deloss_s.almanacc.background

import android.app.Activity
import android.appwidget.AppWidgetManager
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.Button
import android.widget.CheckBox
import android.widget.CompoundButton
import android.widget.LinearLayout
import android.widget.RadioButton
import android.widget.RadioGroup
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.Switch
import android.widget.TextView
import java.util.Calendar

/** Receives a tap on a row of a widget and is gone at once. */
class WidgetTapActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val task = intent.getLongExtra(Widgets.TASK, 0)
        val target = intent.getStringExtra(Widgets.OPEN)
        if (task != 0L) complete(task, intent.getBooleanExtra(Widgets.COMPLETED, true))
        else if (target != null) startActivity(Widgets.openIntent(this, target))
        finish()
    }

    private fun complete(task: Long, completed: Boolean) {
        val context = applicationContext
        Widgets.run {
            NativeSync.provideSecrets(SecretStore(context))
            NativeSync.completeTask(dataDirectory(context), task, completed)
            if (completed) WidgetPlace.noteCompleted(context, task)
            Widgets.refresh(context)
            SyncWorker.soon(context)
        }
    }
}

/** The settings of one widget. The launcher opens them. */
class WidgetSettingsActivity : Activity() {
    private var id = AppWidgetManager.INVALID_APPWIDGET_ID
    private lateinit var page: LinearLayout

    /** Each part of the page adds its answer. */
    private val answers = mutableListOf<(WidgetSettings) -> WidgetSettings>()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        id = intent.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, id)
        setResult(RESULT_CANCELED, result())
        val provider = AppWidgetManager.getInstance(this).getAppWidgetInfo(id)?.provider
        // Other apps can start this activity, but only our own widgets have settings here.
        if (provider?.packageName != packageName) return finish()

        page = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            val space = dp(24)
            setPadding(space, dp(16), space, space)
        }
        setContentView(ScrollView(this).apply {
            fitsSystemWindows = true
            addView(page, MATCH_PARENT, WRAP_CONTENT)
        })
        val today = Day.today()
        Widgets.run {
            val data = runCatching { WidgetData.read(applicationContext, today, today + 1) }.getOrNull()
            runOnUiThread { if (!isDestroyed) show(provider!!.className, data) }
        }
    }

    private fun show(kind: String, data: WidgetData?) {
        val settings = WidgetSettings.load(this, id)
        val isTasks = kind == TasksWidget::class.java.name
        val isLarge = kind == CalendarWidget::class.java.name
        val name = when {
            isTasks -> R.string.widget_tasks
            isLarge -> R.string.widget_calendar
            else -> R.string.widget_month_agenda
        }
        page.addView(label(getString(name), 26f, 0))
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            val scale = slider(R.string.widget_scale, settings.scale, WidgetSettings.SMALLEST, WidgetSettings.LARGEST)
            answers += { it.copy(scale = scale()) }
        }
        if (isLarge) {
            val views = mutableListOf(WidgetSettings.AGENDA to R.string.widget_view_agenda)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                views += WidgetSettings.DAYS to R.string.widget_view_days
                views += WidgetSettings.WEEK to R.string.widget_view_week
            }
            views += WidgetSettings.MONTH to R.string.widget_view_month
            choice(R.string.widget_view, views.map { it.first to getString(it.second) }, settings.view) { old, value ->
                old.copy(view = value)
            }
        }
        if (data == null || (data.calendars.isEmpty() && data.lists.isEmpty())) {
            page.addView(label(getString(if (data == null) R.string.widget_failed else R.string.widget_no_account), 16f, 24))
        } else {
            if (!isTasks) sources(R.string.widget_calendars, data.calendars, settings.calendars) { old, ids ->
                old.copy(calendars = ids)
            }
            val title = if (isTasks) R.string.widget_lists else R.string.widget_lists_in_calendar
            sources(title, data.lists, settings.lists) { old, ids -> old.copy(lists = ids) }
        }
        if (isTasks) {
            val completed = switch(R.string.widget_show_completed, settings.completed)
            answers += { it.copy(completed = completed.isChecked) }
        }
        choice(
            R.string.widget_background,
            listOf(
                WidgetSettings.SYSTEM to getString(R.string.widget_theme_system),
                WidgetSettings.LIGHT to getString(R.string.widget_theme_light),
                WidgetSettings.DARK to getString(R.string.widget_theme_dark),
            ),
            settings.theme,
        ) { old, value -> old.copy(theme = value) }
        if (!isTasks) {
            // 4 January 1970 was a Sunday.
            val day = { number: Int -> "$number" to Day(2L + number).format("EEEE") }
            choice(
                R.string.widget_week_start,
                listOf(day(Calendar.MONDAY), day(Calendar.SUNDAY), "0" to getString(R.string.widget_theme_system)),
                "${settings.weekStart}",
            ) { old, value -> old.copy(weekStart = value.toInt()) }
        }
        page.addView(Button(this).apply {
            setText(R.string.widget_save)
            setOnClickListener { save() }
        }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(28) })
    }

    private fun save() {
        answers.fold(WidgetSettings()) { settings, answer -> answer(settings) }.save(this, id)
        WidgetPlace.set(this, id, 0)
        Widgets.refreshSoon(this)
        setResult(RESULT_OK, result())
        finish()
    }

    private fun result() = Intent().putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, id)

    private fun choice(
        title: Int,
        options: List<Pair<String, String>>,
        current: String,
        answer: (WidgetSettings, String) -> WidgetSettings,
    ) {
        page.addView(label(getString(title), 16f, 24))
        val group = RadioGroup(this)
        val buttons = options.map { (value, text) ->
            val button = RadioButton(this)
            button.id = View.generateViewId()
            button.text = text
            button.minHeight = dp(48)
            group.addView(button, MATCH_PARENT, WRAP_CONTENT)
            value to button
        }
        group.check((buttons.find { it.first == current } ?: buttons.first()).second.id)
        page.addView(group)
        answers += { old -> answer(old, buttons.first { it.second.isChecked }.first) }
    }

    /** A switch for the choice of the app, and boxes for a choice of one's own. */
    private fun sources(
        title: Int,
        sources: List<Source>,
        chosen: Set<Long>?,
        answer: (WidgetSettings, Set<Long>?) -> WidgetSettings,
    ) {
        if (sources.isEmpty()) return
        page.addView(label(getString(title), 16f, 24))
        val same = switch(R.string.widget_as_in_app, chosen == null)
        val own = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        val boxes = sources.groupBy { it.account }.flatMap { (account, all) ->
            own.addView(label(account, 13f, 8))
            all.map { source ->
                val box = CheckBox(this)
                box.text = source.name
                box.minHeight = dp(48)
                box.isChecked = if (chosen == null) source.visible else source.id in chosen
                box.buttonTintList = android.content.res.ColorStateList.valueOf(source.color)
                own.addView(box, MATCH_PARENT, WRAP_CONTENT)
                source.id to box
            }
        }
        val update = { own.visibility = if (same.isChecked) View.GONE else View.VISIBLE }
        same.setOnCheckedChangeListener { _, _ -> update() }
        update()
        page.addView(own)
        answers += { old ->
            answer(old, if (same.isChecked) null else boxes.filter { it.second.isChecked }.map { it.first }.toSet())
        }
    }

    /** In percent, in steps of 5. Gives a way to ask for the answer. */
    private fun slider(title: Int, current: Int, least: Int, most: Int): () -> Int {
        val step = 5
        val value = { progress: Int -> least + progress * step }
        val text = { progress: Int -> "${getString(title)}: ${value(progress)} %" }
        val bar = SeekBar(this)
        bar.max = (most - least) / step
        bar.progress = (current - least) / step
        bar.minimumHeight = dp(48)
        val name = label(text(bar.progress), 16f, 24)
        bar.contentDescription = getString(title)
        bar.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(bar: SeekBar, progress: Int, byUser: Boolean) {
                name.text = text(progress)
            }
            override fun onStartTrackingTouch(bar: SeekBar) = Unit
            override fun onStopTrackingTouch(bar: SeekBar) = Unit
        })
        page.addView(name)
        page.addView(bar, MATCH_PARENT, WRAP_CONTENT)
        return { value(bar.progress) }
    }

    @Suppress("UseSwitchCompatOrMaterialCode")
    private fun switch(text: Int, checked: Boolean): CompoundButton = Switch(this).apply {
        setText(text)
        isChecked = checked
        textSize = 16f
        minHeight = dp(52)
        page.addView(this, MATCH_PARENT, WRAP_CONTENT)
    }

    private fun label(text: String, size: Float, above: Int) = TextView(this).apply {
        this.text = text
        textSize = size
        setPadding(0, dp(above), 0, dp(4))
        if (size > 13f) typeface = android.graphics.Typeface.create("sans-serif-medium", 0)
    }

    private fun dp(value: Int) = (value * resources.displayMetrics.density).toInt()
}
