package app.tauri.atvadb

import android.os.SystemClock
import android.view.KeyEvent

object RemoteVolumeKeys {
  private val policy = VolumeKeyPolicy()
  private var send: ((String, String, Boolean) -> Unit)? = null
  private var owner = ""

  fun watch(callback: (String, String, Boolean) -> Unit) { send = callback }

  fun configure(enabled: Boolean, owner: String) {
    this.owner = owner
    policy.configure(enabled && send != null, SystemClock.uptimeMillis(), owner)
  }

  fun clear() {
    policy.clear()
  }

  fun dispatch(event: KeyEvent, focused: Boolean): Boolean {
    val key = when (event.keyCode) {
      KeyEvent.KEYCODE_VOLUME_UP -> "volume_up"
      KeyEvent.KEYCODE_VOLUME_DOWN -> "volume_down"
      else -> return false
    }
    if (event.action != KeyEvent.ACTION_DOWN && event.action != KeyEvent.ACTION_UP) return false
    return policy.handle(event.keyCode, event.action == KeyEvent.ACTION_DOWN,
      event.repeatCount, focused, SystemClock.uptimeMillis()) { repeat ->
      try { send?.invoke(owner, key, repeat) } catch (_: Exception) { clear() }
    }
  }
}
