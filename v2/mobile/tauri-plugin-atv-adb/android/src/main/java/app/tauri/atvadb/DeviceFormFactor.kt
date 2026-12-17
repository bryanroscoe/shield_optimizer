package app.tauri.atvadb

// Pure runtime form-factor and local Fire OS classification, tested on JVM.
// Matches core `engine::detection::fire_os_evidence`:
// - UI_MODE_TYPE_TELEVISION (0x04) under UI_MODE_TYPE_MASK (0x0f) signals an Android TV / Fire TV.
// - Fire OS TV requires model starting with "AFT" (case-insensitive) or `com.amazon.tv.launcher`
//   installed; manufacturer "Amazon" alone is never sufficient (tablets/Echo).
// - Unreadable values remain "unknown", never claiming NotFireOs.
internal data class RuntimeFormFactorSnapshot(
  val isTelevision: Boolean,
  val hasLeanback: Boolean,
  val fireOsEvidence: String,
  val androidSdk: Int?,
)

internal object DeviceFormFactor {
  const val UI_MODE_TYPE_MASK = 0x0f
  const val UI_MODE_TYPE_TELEVISION = 0x04
  const val AMAZON_LAUNCHER_PACKAGE = "com.amazon.tv.launcher"

  const val FIRE_OS = "fire_os"
  const val NOT_FIRE_OS = "not_fire_os"
  const val UNKNOWN = "unknown"

  fun classify(
    uiMode: Int,
    hasLeanback: Boolean,
    model: String?,
    hasAmazonLauncher: Boolean?,
    androidSdk: Int?,
  ): RuntimeFormFactorSnapshot {
    val isTelevision = (uiMode and UI_MODE_TYPE_MASK) == UI_MODE_TYPE_TELEVISION
    val trimmedModel = model?.trim()?.takeIf { it.isNotEmpty() && !it.equals("unknown", ignoreCase = true) }
    val modelIsAft = trimmedModel != null && trimmedModel.length >= 3 &&
      trimmedModel.substring(0, 3).equals("aft", ignoreCase = true)

    val fireOsEvidence = when {
      modelIsAft || hasAmazonLauncher == true -> FIRE_OS
      trimmedModel != null && hasAmazonLauncher == false -> NOT_FIRE_OS
      else -> UNKNOWN
    }

    return RuntimeFormFactorSnapshot(
      isTelevision = isTelevision,
      hasLeanback = hasLeanback,
      fireOsEvidence = fireOsEvidence,
      androidSdk = androidSdk?.takeIf { it > 0 },
    )
  }
}
