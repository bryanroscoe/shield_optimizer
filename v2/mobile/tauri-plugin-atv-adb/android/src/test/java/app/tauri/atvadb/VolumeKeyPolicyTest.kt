package app.tauri.atvadb

import org.junit.Assert.*
import org.junit.Test

class VolumeKeyPolicyTest {
  @Test fun onlyAnActiveFocusedLeaseCapturesNewPresses() {
    val policy = VolumeKeyPolicy()
    var sent = 0
    fun press(now: Long, focused: Boolean = true) = policy.handle(24, true, 0, focused, now) { sent++ }
    assertFalse(press(1))
    policy.configure(true, 10)
    assertFalse(press(20, false))
    assertTrue(press(20))
    assertEquals(1, sent)
    assertTrue(policy.handle(24, false, 0, true, 30) { fail() })
    assertFalse(press(1610))
    policy.configure(true, 1700)
    policy.clear()
    assertFalse(press(1710))
  }

  @Test fun aHeldKeyCannotStartControllingAnotherContext() {
    val policy = VolumeKeyPolicy()
    val sent = mutableListOf<Boolean>()
    policy.configure(true, 10)
    assertFalse(policy.handle(24, true, 1, true, 20) { fail() })
    assertTrue(policy.handle(24, true, 0, true, 20) { sent.add(it) })
    assertTrue(policy.handle(24, true, 1, true, 50) { fail() })
    assertTrue(policy.handle(24, true, 2, true, 200) { sent.add(it) })
    policy.configure(false, 210)
    assertTrue(policy.handle(24, true, 3, true, 400) { fail() })
    assertTrue(policy.handle(24, false, 0, true, 410) { fail() })
    assertFalse(policy.handle(24, true, 0, true, 420) { fail() })
    policy.configure(true, 500, "other-tv")
    assertTrue(policy.handle(25, true, 0, true, 510) { sent.add(it) })
    policy.configure(true, 520, "third-tv")
    assertTrue(policy.handle(25, true, 1, true, 900) { fail("held key crossed sessions") })
    assertTrue(policy.handle(25, false, 0, true, 910) { fail() })
    assertEquals(listOf(false, true, false), sent)
  }
}
