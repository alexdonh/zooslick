package com.zooslick.app.shared

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.zooslick.app.AppModel
import com.zooslick.app.ConversationDestination
import com.zooslick.app.R
import com.zooslick.app.ZooslickTheme
import com.zooslick.app.content.MessageContentView
import com.zooslick.core.ActivityKind
import com.zooslick.ffi.FfiSearchHit

@Composable
fun MessageCard(
    app: AppModel,
    accountId: Long,
    hit: FfiSearchHit,
    onOpen: (ConversationDestination) -> Unit,
    modifier: Modifier = Modifier,
    isUnread: Boolean = false,
    kind: ActivityKind? = null,
    headerExtra: @Composable () -> Unit = {},
    footer: @Composable () -> Unit = {},
) {
    val colors = ZooslickTheme.colors
    var isRevealed by rememberSaveable(hit.messageId.toLong()) { mutableStateOf(false) }
    Column(
        modifier = modifier
            .fillMaxWidth()
            .clickable {
                onOpen(
                    ConversationDestination(
                        accountId = accountId,
                        target = hit.target,
                        nearMessageId = hit.messageId,
                    ),
                )
            }
            .padding(horizontal = 12.dp, vertical = 10.dp)
            .semantics(mergeDescendants = false) {},
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            if (isUnread) {
                Box(
                    modifier = Modifier
                        .size(8.dp)
                        .background(colors.badge, CircleShape)
                        .semantics { contentDescription = "Unread" },
                )
            }
            kind?.let {
                Icon(it.icon, contentDescription = it.label, tint = colors.textMuted, modifier = Modifier.size(16.dp))
            }
            Text(
                text = placeName(hit.place),
                style = MaterialTheme.typography.labelMedium,
                fontWeight = FontWeight.SemiBold,
                color = colors.accent,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            Text(
                text = shortTime(hit.timestamp),
                style = MaterialTheme.typography.labelSmall,
                color = colors.textMuted,
            )
            headerExtra()
        }
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.Top,
        ) {
            ZooslickAsyncImage(
                app = app,
                accountId = accountId,
                url = hit.avatarUrl,
                contentDescription = null,
                modifier = Modifier.size(32.dp).clip(RoundedCornerShape(ZooslickTheme.cornerRadius)),
            )
            Spacer(Modifier.width(10.dp))
            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        text = hit.senderName,
                        style = MaterialTheme.typography.bodyMedium,
                        fontWeight = FontWeight.Bold,
                        color = colors.textPrimary,
                    )
                    if (hit.senderIsBot) BotBadge()
                }
                if (hit.senderMuted && !isRevealed) {
                    TextButton(onClick = { isRevealed = true }) { Text("You muted this person. Show message") }
                } else {
                    MessageContentView(
                        app = app,
                        accountId = accountId,
                        blocks = hit.content,
                        onOpenLink = null,
                        onOpenImage = null,
                    )
                }
                footer()
            }
        }
    }
}

private val ActivityKind.icon: Int
    get() = when (this) {
        ActivityKind.MENTION -> R.drawable.tabler_at
        ActivityKind.THREAD -> R.drawable.tabler_messages
        ActivityKind.REACTION -> R.drawable.tabler_mood_smile
    }

private val ActivityKind.label: String
    get() = when (this) {
        ActivityKind.MENTION -> "Mention"
        ActivityKind.THREAD -> "Thread"
        ActivityKind.REACTION -> "Reaction"
    }
