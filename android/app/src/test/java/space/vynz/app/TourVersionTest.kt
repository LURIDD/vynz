package space.vynz.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class TourVersionTest {
    @Test
    fun minorIgnoresPatchAndPreRelease() {
        assertEquals("0.4", minorOf("0.4.2"))
        assertEquals("0.3", minorOf("v0.3.0-beta.1"))
        assertNull(minorOf(""))
        assertNull(minorOf("x"))
    }

    @Test
    fun onlyMinorAndMajorUpdatesGetTheTour() {
        assertTrue(isFeatureUpdate("0.3.0-beta.1", "0.4.0"))
        assertTrue(isFeatureUpdate("0.9.1", "1.0.0"))
        assertFalse(isFeatureUpdate("0.4.0", "0.4.1"))
        // Kaydı olmayan eski kurulum: güncelleme sayılır.
        assertTrue(isFeatureUpdate("", "0.4.0"))
    }
}
