package com.zooslack.app.shared

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.zooslack.app.ZooslackTheme
import com.zooslack.core.RecentConversation

/** A conversation with what was written last. */
@Composable
fun ConversationLine(
    row: RecentConversation,
    name: String,
    isHighlighted: Boolean,
    picture: @Composable () -> Unit,
    modifier: Modifier = Modifier,
    besideName: @Composable () -> Unit = {},
) {
    val colors = ZooslackTheme.colors
    val isUnread = row.unread > 0u
    Row(
        modifier = modifier.fillMaxWidth().heightIn(min = 64.dp).padding(horizontal = 16.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.Top,
    ) {
        picture()
        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(
                    modifier = Modifier.weight(1f),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        name,
                        fontWeight = if (isUnread) FontWeight.Bold else FontWeight.Normal,
                        color = colors.textPrimary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    besideName()
                }
                if (row.timestamp > 0) {
                    Text(shortTime(row.timestamp), style = MaterialTheme.typography.labelSmall, color = colors.textMuted)
                }
            }
            Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    if (row.senderName.isEmpty()) row.text else "${row.senderName}: ${row.text}",
                    style = MaterialTheme.typography.bodySmall,
                    color = if (isUnread) colors.textPrimary else colors.textMuted,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                if (isUnread) BadgePill(row.unread, highlight = isHighlighted)
            }
        }
    }
}
