package com.zooslack.app.shared

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.zooslack.app.AppModel
import com.zooslack.app.ConversationDestination
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.content.MessageContentView
import com.zooslack.ffi.FfiSearchHit

@Composable
fun MessageCard(
    app: AppModel,
    accountId: Long,
    hit: FfiSearchHit,
    onOpen: (ConversationDestination) -> Unit,
    modifier: Modifier = Modifier,
    headerExtra: @Composable () -> Unit = {},
) {
    val colors = ZooslackTheme.colors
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
            Text(
                text = placeName(hit.place),
                style = MaterialTheme.typography.labelMedium,
                fontWeight = FontWeight.SemiBold,
                color = colors.accent,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
            Spacer(Modifier.weight(1f))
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
            ZooslackAsyncImage(
                app = app,
                accountId = accountId,
                url = hit.avatarUrl,
                contentDescription = null,
                modifier = Modifier.size(32.dp).clip(RoundedCornerShape(ZooslackTheme.cornerRadius)),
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
                MessageContentView(
                    app = app,
                    accountId = accountId,
                    blocks = hit.content,
                    onOpenLink = null,
                    onOpenImage = null,
                )
            }
        }
    }
}
