package space.vynz.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class UpdateCheckerTest {
    @Test
    fun versionComparison() {
        assertTrue(isNewerVersion("0.2.1", "0.2.0"))
        assertTrue(isNewerVersion("v0.3.0", "0.2.9"))
        assertTrue(isNewerVersion("1.0.0", "0.9.9"))
        assertTrue(isNewerVersion("0.3.0", "0.3.0-beta.1"))

        assertFalse(isNewerVersion("0.2.0", "0.2.0"))
        assertFalse(isNewerVersion("v0.2.0", "0.2.0"))
        assertFalse(isNewerVersion("0.1.9", "0.2.0"))
        assertFalse(isNewerVersion("0.2.0-beta.1", "0.2.0"))
        assertFalse(isNewerVersion("0.1.0-alpha.4", "0.2.0"))
        assertFalse(isNewerVersion("invalid", "0.2.0"))
        assertFalse(isNewerVersion("", "0.2.0"))
    }

    @Test
    fun androidTagFiltering() {
        assertEquals("0.3.0", parseAndroidTag("android-v0.3.0"))
        assertEquals("1.2.3-beta.1", parseAndroidTag("android-v1.2.3-beta.1"))

        // Masaüstü etiketleri asla kabul edilmez.
        assertNull(parseAndroidTag("v0.5.0"))
        assertNull(parseAndroidTag("0.5.0"))
        assertNull(parseAndroidTag("desktop-v0.5.0"))
        assertNull(parseAndroidTag("android-v"))
        assertNull(parseAndroidTag("android-vabc"))
    }

    @Test
    fun ignoresDesktopReleasesAndPicksHighestAndroid() {
        val releases = listOf(
            ReleaseEntry("v0.5.9", "https://github.com/LURIDD/vynz/releases/tag/v0.5.9", draft = false),
            ReleaseEntry("android-v0.4.0-rc.1", "https://github.com/LURIDD/vynz/releases/tag/android-v0.4.0-rc.1", draft = false),
            ReleaseEntry("android-v0.5.0", "https://github.com/LURIDD/vynz/releases/tag/android-v0.5.0", draft = true),
            ReleaseEntry("android-v0.2.1", "https://github.com/LURIDD/vynz/releases/tag/android-v0.2.1", draft = false),
            ReleaseEntry("android-v0.3.0", "https://github.com/LURIDD/vynz/releases/tag/android-v0.3.0", draft = false),
            ReleaseEntry("android-v0.2.0", "https://github.com/LURIDD/vynz/releases/tag/android-v0.2.0", draft = false),
        )
        val found = findLatestAndroidUpdate(releases, "0.2.0")
        assertEquals(UpdateInfo("0.3.0", "https://github.com/LURIDD/vynz/releases/tag/android-v0.3.0"), found)
    }

    @Test
    fun returnsNullWhenOnlyDesktopReleasesExist() {
        val releases = listOf(
            ReleaseEntry("v0.5.0", "https://github.com/LURIDD/vynz/releases/tag/v0.5.0", draft = false),
            ReleaseEntry("v1.0.0", "https://github.com/LURIDD/vynz/releases/tag/v1.0.0", draft = false),
        )
        assertNull(findLatestAndroidUpdate(releases, "0.2.0"))
    }

    @Test
    fun returnsNullWhenUpToDate() {
        val releases = listOf(
            ReleaseEntry("android-v0.2.0", "https://github.com/LURIDD/vynz/releases/tag/android-v0.2.0", draft = false),
            ReleaseEntry("android-v0.1.5", "https://github.com/LURIDD/vynz/releases/tag/android-v0.1.5", draft = false),
        )
        assertNull(findLatestAndroidUpdate(releases, "0.2.0"))
    }

    @Test
    fun preReleaseOrder() {
        assertTrue(isNewerVersion("0.3.0-beta.2", "0.3.0-beta.1"))
        assertTrue(isNewerVersion("0.3.0-beta.10", "0.3.0-beta.9"))
        assertTrue(isNewerVersion("0.3.0-rc.1", "0.3.0-beta.3"))
        assertTrue(isNewerVersion("0.3.0", "0.3.0-rc.1"))
        assertFalse(isNewerVersion("0.3.0-beta.1", "0.3.0-beta.1"))
        assertFalse(isNewerVersion("0.3.0-beta.", "0.2.0"))
    }

    @Test
    fun betasAreOfferedOnlyToBetaUsers() {
        fun entry(v: String) =
            ReleaseEntry("android-v$v", "https://github.com/LURIDD/vynz/releases/tag/android-v$v", draft = false)
        val betas = listOf(entry("0.3.0-beta.1"), entry("0.3.0-beta.2"))
        assertEquals("0.3.0-beta.2", findLatestAndroidUpdate(betas, "0.3.0-beta.1")?.version)
        assertNull(findLatestAndroidUpdate(betas, "0.2.0"))
        assertEquals("0.3.0", findLatestAndroidUpdate(betas + entry("0.3.0"), "0.3.0-beta.2")?.version)
    }

    @Test
    fun apkAssetNeedsRepoUrlAndDigest() {
        val url = "https://github.com/LURIDD/vynz/releases/download/android-v0.4.1/vynz-android-0.4.1.apk"
        val sha = "3fe5d972cc4c10bb00e254def1c940ab2d5a4463bec7341017caa80ddce3880a"
        assertEquals(ApkAsset(url, sha), parseApkAsset("vynz-android-0.4.1.apk", url, "sha256:$sha"))
        assertNull(parseApkAsset("vynz-android-0.4.1.apk", url, ""))
        assertNull(parseApkAsset("vynz-android-0.4.1.apk", url, "sha256:abc"))
        assertNull(parseApkAsset("SHA256SUMS", url, "sha256:$sha"))
        assertNull(parseApkAsset("vynz-android-0.4.1.apk", "https://example.com/vynz.apk", "sha256:$sha"))
    }

    @Test
    fun apkTravelsWithTheRelease() {
        val apk = ApkAsset("https://github.com/LURIDD/vynz/releases/download/android-v0.4.1/a.apk", "0".repeat(64))
        val r = ReleaseEntry("android-v0.4.1", "https://github.com/LURIDD/vynz/releases/tag/android-v0.4.1", draft = false, apk = apk)
        assertEquals(apk, findLatestAndroidUpdate(listOf(r), "0.4.0")?.apk)
    }
}
