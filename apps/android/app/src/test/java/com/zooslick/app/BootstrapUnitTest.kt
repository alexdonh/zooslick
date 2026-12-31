package com.zooslick.app

import org.junit.Assert.assertEquals
import org.junit.Test

class BootstrapUnitTest {
    @Test
    fun packageNameMatchesConfig() {
        assertEquals("com.zooslick.app", BuildConfig.APPLICATION_ID)
    }
}
