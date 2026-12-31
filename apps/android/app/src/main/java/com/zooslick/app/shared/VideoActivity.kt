package com.zooslick.app.shared

import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.os.Bundle
import android.view.Gravity
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.widget.FrameLayout
import android.widget.ImageButton
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.annotation.OptIn
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.media3.common.AudioAttributes
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.ui.PlayerView
import com.zooslick.app.R
import java.io.File

/** Plays a downloaded video. The settings in its controls have the speed. */
@OptIn(UnstableApi::class)
class VideoActivity : ComponentActivity() {
    private lateinit var player: ExoPlayer

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val dark = SystemBarStyle.dark(Color.TRANSPARENT)
        enableEdgeToEdge(dark, dark)
        val path = intent.getStringExtra(PATH) ?: return finish()
        player = ExoPlayer.Builder(this).setAudioAttributes(AudioAttributes.DEFAULT, true).build().apply {
            setMediaItem(MediaItem.fromUri(Uri.fromFile(File(path))), savedInstanceState?.getLong(POSITION) ?: 0)
            playWhenReady = savedInstanceState == null
            addListener(object : Player.Listener {
                override fun onPlayerError(error: PlaybackException) {
                    // another app may know this kind
                    openLocalFile(this@VideoActivity, path)
                    finish()
                }
            })
            prepare()
        }
        val margin = (12 * resources.displayMetrics.density).toInt()
        val close = ImageButton(this).apply {
            setImageResource(R.drawable.tabler_x)
            setColorFilter(Color.WHITE)
            setBackgroundColor(Color.TRANSPARENT)
            setPadding(margin, margin, margin, margin)
            contentDescription = "Close"
            setOnClickListener { finish() }
        }
        val video = PlayerView(this).apply {
            player = this@VideoActivity.player
            keepScreenOn = true
            setShowPreviousButton(false)
            setShowNextButton(false)
            setControllerVisibilityListener(PlayerView.ControllerVisibilityListener { close.visibility = it })
        }
        val all = FrameLayout(this).apply {
            setBackgroundColor(Color.BLACK)
            addView(video, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
            addView(close, FrameLayout.LayoutParams(4 * margin, 4 * margin, Gravity.TOP or Gravity.END))
        }
        ViewCompat.setOnApplyWindowInsetsListener(all) { view, insets ->
            val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
            view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
            insets
        }
        setContentView(all)
    }

    override fun onStop() {
        super.onStop()
        if (::player.isInitialized) player.pause()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        if (::player.isInitialized) outState.putLong(POSITION, player.currentPosition)
    }

    override fun onDestroy() {
        super.onDestroy()
        if (::player.isInitialized) player.release()
    }

    companion object {
        private const val PATH = "path"
        private const val POSITION = "position"
        private val VIDEOS = setOf("m4v", "mkv", "mov", "mp4", "webm")

        fun isVideo(path: String) = File(path).extension.lowercase() in VIDEOS

        fun open(context: Context, path: String) =
            context.startActivity(Intent(context, VideoActivity::class.java).putExtra(PATH, path))
    }
}
