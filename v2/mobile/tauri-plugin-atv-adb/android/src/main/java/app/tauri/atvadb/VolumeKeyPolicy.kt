package app.tauri.atvadb

internal class VolumeKeyPolicy {
  private var expiresAt = 0L
  private val held = mutableMapOf<Int, String>()
  private var owner = ""
  private var lastRepeat = 0L

  fun configure(enabled: Boolean, now: Long, owner: String = "default") {
    this.owner = owner
    expiresAt = if (enabled) now + 1600 else 0
  }

  fun clear() { expiresAt = 0 }

  // Keep an intercepted press paired with its release even if its lease ends.
  fun handle(key: Int, down: Boolean, repeat: Int, focused: Boolean, now: Long,
             send: (Boolean) -> Unit): Boolean {
    if (!down) return held.remove(key) != null
    if (repeat > 0) {
      if (key !in held) return false
      if (held[key] == owner && focused && now < expiresAt && now - lastRepeat >= 140) {
        lastRepeat = now
        send(true)
      }
      return true
    }
    if (!focused || now >= expiresAt) return false
    held[key] = owner
    lastRepeat = now
    send(false)
    return true
  }
}
