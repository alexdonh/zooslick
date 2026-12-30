package com.zooslack.app.shared

import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.window.Dialog
import androidx.compose.material3.AlertDialog
import com.zooslack.core.Title
import com.zooslack.ffi.localClockText
import com.zooslack.ffi.localDayText
import com.zooslack.ffi.localTimestampSeconds
import com.zooslack.ffi.timeChoicesList
import java.time.Instant
import java.time.ZoneId
import java.time.ZoneOffset

fun shortTime(seconds: Long): String {
    val today = localDayText(System.currentTimeMillis() / 1000)
    val day = localDayText(seconds)
    return if (day == today) localClockText(seconds) else day
}

fun placeName(title: Title): String {
    if (title.isDirect) return title.name
    val topic = title.topic
    return if (topic.isNullOrEmpty()) "#${title.name}" else "#${title.name} › $topic"
}

@Composable
fun TimeChoicesMenuItems(
    onPick: (Long) -> Unit,
    onChooseOther: () -> Unit,
) {
    val choices = remember { timeChoicesList() }
    choices.forEach { choice ->
        DropdownMenuItem(
            text = { Text(choice.name) },
            onClick = { onPick(choice.at) },
        )
    }
    DropdownMenuItem(
        text = { Text("Choose a time…") },
        onClick = onChooseOther,
    )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ChooseDayDialog(
    onDismiss: () -> Unit,
    onPick: (Long) -> Unit,
) {
    val dateState = rememberDatePickerState(initialSelectedDateMillis = System.currentTimeMillis())
    DatePickerDialog(
        onDismissRequest = onDismiss,
        confirmButton = {
            TextButton(
                onClick = {
                    val millis = dateState.selectedDateMillis ?: System.currentTimeMillis()
                    val utcDate = Instant.ofEpochMilli(millis).atZone(ZoneOffset.UTC).toLocalDate()
                    val localStart = utcDate.atStartOfDay(ZoneId.systemDefault()).toEpochSecond()
                    onDismiss()
                    onPick(localStart)
                },
            ) { Text("Go") }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("Cancel") }
        },
    ) {
        DatePicker(state = dateState)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ChooseTimeDialog(
    title: String,
    allowPast: Boolean = false,
    onDismiss: () -> Unit,
    onPick: (Long) -> Unit,
) {
    var pickingTime by remember { mutableStateOf(false) }
    val defaultInstant = remember { Instant.now().plusSeconds(3600).atZone(ZoneId.systemDefault()) }
    val dateState = rememberDatePickerState(initialSelectedDateMillis = defaultInstant.toInstant().toEpochMilli())
    val timeState = rememberTimePickerState(
        initialHour = defaultInstant.hour,
        initialMinute = defaultInstant.minute,
    )

    if (!pickingTime) {
        DatePickerDialog(
            onDismissRequest = onDismiss,
            confirmButton = {
                TextButton(onClick = { pickingTime = true }) { Text("Next") }
            },
            dismissButton = {
                TextButton(onClick = onDismiss) { Text("Cancel") }
            },
        ) {
            DatePicker(state = dateState)
        }
    } else {
        AlertDialog(
            onDismissRequest = onDismiss,
            title = { Text(title) },
            text = { TimePicker(state = timeState) },
            confirmButton = {
                TextButton(
                    onClick = {
                        val millis = dateState.selectedDateMillis ?: defaultInstant.toInstant().toEpochMilli()
                        val utcDate = Instant.ofEpochMilli(millis).atZone(ZoneOffset.UTC).toLocalDate()
                        val chosen = localTimestampSeconds(
                            year = utcDate.year,
                            month = utcDate.monthValue.toUInt(),
                            day = utcDate.dayOfMonth.toUInt(),
                            hour = timeState.hour.toUInt(),
                            minute = timeState.minute.toUInt(),
                        ) ?: utcDate.atTime(timeState.hour, timeState.minute)
                            .atZone(ZoneId.systemDefault())
                            .toEpochSecond()
                        val now = System.currentTimeMillis() / 1000
                        onDismiss()
                        onPick(if (!allowPast && chosen < now) now + 60 else chosen)
                    },
                ) { Text("Done") }
            },
            dismissButton = {
                TextButton(onClick = { pickingTime = false }) { Text("Back") }
            },
        )
    }
}
