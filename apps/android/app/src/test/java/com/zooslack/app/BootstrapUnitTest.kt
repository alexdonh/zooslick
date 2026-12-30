package com.zooslack.app

import org.junit.Assert.assertEquals
import org.junit.Test

class BootstrapUnitTest {
    @Test
    fun packageNameMatchesConfig() {
        assertEquals("com.zooslack.app", BuildConfig.APPLICATION_ID)
    }
}
