package com.zooslack.app.shared

import androidx.compose.material3.IconButton
import androidx.compose.runtime.Composable
import com.zooslack.app.R

@Composable
fun BackButton(onBack: () -> Unit) {
    IconButton(onClick = onBack) { Icon(R.drawable.tabler_arrow_left, contentDescription = "Back") }
}
