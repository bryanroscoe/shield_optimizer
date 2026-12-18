package app.tauri.atvadb

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DeviceFormFactorTest {
  @Test fun detectsAndroidTvUiModeAndNonFireOs() {
    val snap = DeviceFormFactor.classify(
      uiMode = 0x24, // UI_MODE_NIGHT_YES (0x20) | UI_MODE_TYPE_TELEVISION (0x04)
      hasLeanback = true,
      model = "SHIELD Android TV",
      hasAmazonLauncher = false,
      androidSdk = 30,
    )
    assertTrue(snap.isTelevision)
    assertTrue(snap.hasLeanback)
    assertEquals(DeviceFormFactor.NOT_FIRE_OS, snap.fireOsEvidence)
    assertEquals(30, snap.androidSdk)
  }

  @Test fun detectsPhoneUiMode() {
    val snap = DeviceFormFactor.classify(
      uiMode = 0x11, // UI_MODE_NIGHT_NO (0x10) | UI_MODE_TYPE_NORMAL (0x01)
      hasLeanback = false,
      model = "Pixel 10 Pro",
      hasAmazonLauncher = false,
      androidSdk = 36,
    )
    assertFalse(snap.isTelevision)
    assertFalse(snap.hasLeanback)
    assertEquals(DeviceFormFactor.NOT_FIRE_OS, snap.fireOsEvidence)
  }

  @Test fun detectsFireOsFromAftModelOrAmazonTvLauncher() {
    val stick = DeviceFormFactor.classify(
      uiMode = DeviceFormFactor.UI_MODE_TYPE_TELEVISION,
      hasLeanback = true,
      model = "AFTKRT",
      hasAmazonLauncher = false,
      androidSdk = 30,
    )
    assertTrue(stick.isTelevision)
    assertEquals(DeviceFormFactor.FIRE_OS, stick.fireOsEvidence)

    val edition = DeviceFormFactor.classify(
      uiMode = DeviceFormFactor.UI_MODE_TYPE_TELEVISION,
      hasLeanback = true,
      model = "Hisense 4K TV",
      hasAmazonLauncher = true,
      androidSdk = 30,
    )
    assertEquals(DeviceFormFactor.FIRE_OS, edition.fireOsEvidence)
  }

  @Test fun unreadableModelOrPackageReadStaysUnknown() {
    val unknown = DeviceFormFactor.classify(
      uiMode = DeviceFormFactor.UI_MODE_TYPE_TELEVISION,
      hasLeanback = true,
      model = "unknown",
      hasAmazonLauncher = false,
      androidSdk = 34,
    )
    assertEquals(DeviceFormFactor.UNKNOWN, unknown.fireOsEvidence)

    val unreadLauncher = DeviceFormFactor.classify(
      uiMode = DeviceFormFactor.UI_MODE_TYPE_TELEVISION,
      hasLeanback = true,
      model = "Chromecast",
      hasAmazonLauncher = null,
      androidSdk = 31,
    )
    assertEquals(DeviceFormFactor.UNKNOWN, unreadLauncher.fireOsEvidence)
  }
}
