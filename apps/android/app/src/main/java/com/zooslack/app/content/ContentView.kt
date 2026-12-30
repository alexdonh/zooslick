package com.zooslack.app.content

import android.widget.ImageView
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CheckBox
import androidx.compose.material.icons.outlined.CheckBoxOutlineBlank
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material.icons.outlined.PlayCircle
import androidx.compose.material.icons.outlined.RadioButtonUnchecked
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.Placeholder
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.zooslack.app.AppModel
import com.zooslack.app.ZooslackColors
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.shared.EmojiView
import com.zooslack.app.shared.ZooslackAsyncImage
import com.zooslack.app.shared.copyToClipboard
import com.zooslack.app.shared.describeError
import com.zooslack.core.Align
import com.zooslack.core.Block
import com.zooslack.core.CodeSpan
import com.zooslack.core.CodeStyle
import com.zooslack.core.ContentImage
import com.zooslack.core.Inline
import com.zooslack.core.Mark
import com.zooslack.core.Poll
import com.zooslack.core.TodoList
import com.zooslack.ffi.imageFullUrl
import com.zooslack.ffi.localTimeText
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

const val PERSON_LINK_PREFIX = "zooslack-person:"

/** Renders core's typed [Block] tree natively in Compose without WebViews or HTML parsing. */
@Composable
fun MessageContentView(
    app: AppModel,
    accountId: Long?,
    blocks: List<Block>,
    onOpenLink: ((String) -> Unit)? = null,
    onOpenImage: ((ContentImage) -> Unit)? = null,
    modifier: Modifier = Modifier,
) {
    Column(modifier = modifier, verticalArrangement = Arrangement.spacedBy(6.dp)) {
        blocks.forEach { block ->
            BlockView(
                app = app,
                accountId = accountId,
                block = block,
                onOpenLink = onOpenLink,
                onOpenImage = onOpenImage,
            )
        }
    }
}

@Composable
private fun BlockView(
    app: AppModel,
    accountId: Long?,
    block: Block,
    onOpenLink: ((String) -> Unit)?,
    onOpenImage: ((ContentImage) -> Unit)?,
) {
    val colors = ZooslackTheme.colors
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    when (block) {
        is Block.Paragraph -> {
            val inlineImages = block.v1.mapNotNull { (it as? Inline.InlineImage)?.v1 }
            if (inlineImages.size < block.v1.size) {
                InlineTextView(
                    app = app,
                    accountId = accountId,
                    inlines = block.v1,
                    style = MaterialTheme.typography.bodyMedium.copy(color = colors.textPrimary),
                    onOpenLink = onOpenLink,
                )
            }
            if (inlineImages.isNotEmpty()) {
                ImagesRowView(app, accountId, inlineImages, onOpenImage)
            }
        }

        is Block.Heading -> {
            val style = when (block.level.toInt()) {
                1 -> MaterialTheme.typography.titleLarge
                2 -> MaterialTheme.typography.titleMedium
                3 -> MaterialTheme.typography.titleSmall
                else -> MaterialTheme.typography.bodyMedium
            }.copy(fontWeight = FontWeight.Bold, color = colors.textPrimary)
            InlineTextView(app, accountId, block.content, style = style, onOpenLink = onOpenLink)
        }

        is Block.ListBlock -> {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                block.items.forEachIndexed { idx, itemBlocks ->
                    Row(verticalAlignment = Alignment.Top) {
                        val marker = block.start?.let { "${it + idx.toUInt()}." } ?: "•"
                        Text(
                            text = marker,
                            color = colors.textMuted,
                            style = MaterialTheme.typography.bodyMedium,
                            modifier = Modifier.widthIn(min = 20.dp).padding(end = 6.dp),
                            textAlign = TextAlign.End,
                        )
                        MessageContentView(
                            app = app,
                            accountId = accountId,
                            blocks = itemBlocks,
                            onOpenLink = onOpenLink,
                            onOpenImage = onOpenImage,
                            modifier = Modifier.weight(1f),
                        )
                    }
                }
            }
        }

        is Block.Quote -> {
            Row(modifier = Modifier.padding(vertical = 2.dp)) {
                Box(
                    modifier = Modifier
                        .width(3.dp)
                        .background(colors.border, RoundedCornerShape(2.dp))
                        .padding(vertical = 12.dp),
                )
                Spacer(Modifier.width(8.dp))
                MessageContentView(
                    app = app,
                    accountId = accountId,
                    blocks = block.v1,
                    onOpenLink = onOpenLink,
                    onOpenImage = onOpenImage,
                    modifier = Modifier.weight(1f),
                )
            }
        }

        is Block.CodeBlock -> {
            val plain = remember(block.spans) { block.spans.joinToString("") { it.text } }
            var copied by remember { mutableStateOf(false) }
            val playgrounds = remember(accountId, block.language, plain) {
                val lang = block.language
                if (accountId != null && !lang.isNullOrEmpty()) {
                    runCatching { app.core.codePlaygrounds(accountId, lang, plain) }.getOrDefault(emptyList())
                } else {
                    emptyList()
                }
            }
            Surface(
                color = colors.secondaryBackground,
                shape = RoundedCornerShape(ZooslackTheme.cornerRadius),
                border = BorderStroke(1.dp, colors.border),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(modifier = Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Text(
                            text = block.language?.takeIf { it.isNotEmpty() } ?: "code",
                            style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
                            color = colors.textMuted,
                        )
                        Spacer(Modifier.weight(1f))
                        playgrounds.firstOrNull()?.let { pg ->
                            TextButton(onClick = { onOpenLink?.invoke(pg.url) }) {
                                Text(pg.name, style = MaterialTheme.typography.labelSmall)
                            }
                        }
                        TextButton(
                            onClick = {
                                copyToClipboard(context, "code", plain)
                                copied = true
                                scope.launch {
                                    delay(1500)
                                    copied = false
                                }
                            },
                        ) {
                            Text(if (copied) "Copied" else "Copy", style = MaterialTheme.typography.labelSmall)
                        }
                    }
                    Box(modifier = Modifier.horizontalScroll(rememberScrollState())) {
                        SelectionContainer {
                            Text(
                                text = buildCodeAnnotated(block.spans, colors),
                                style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
                            )
                        }
                    }
                }
            }
        }

        is Block.Spoiler -> {
            var expanded by remember { mutableStateOf(false) }
            Surface(
                color = colors.secondaryBackground,
                shape = RoundedCornerShape(ZooslackTheme.cornerRadius),
                border = BorderStroke(1.dp, colors.border),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(modifier = Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Row(
                        modifier = Modifier.fillMaxWidth().clickable { expanded = !expanded },
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Icon(
                            imageVector = if (expanded) Icons.Outlined.ExpandMore else Icons.Outlined.ChevronRight,
                            contentDescription = if (expanded) "Collapse spoiler" else "Expand spoiler",
                            tint = colors.textPrimary,
                            modifier = Modifier.size(18.dp),
                        )
                        Spacer(Modifier.width(4.dp))
                        if (block.header.isEmpty()) {
                            Text("Spoiler", fontWeight = FontWeight.SemiBold, color = colors.textPrimary)
                        } else {
                            MessageContentView(app, accountId, block.header, onOpenLink, onOpenImage, Modifier.weight(1f))
                        }
                    }
                    if (expanded) {
                        HorizontalDivider(color = colors.border)
                        MessageContentView(app, accountId, block.body, onOpenLink, onOpenImage)
                    }
                }
            }
        }

        is Block.Table -> {
            Box(modifier = Modifier.horizontalScroll(rememberScrollState())) {
                Column(
                    modifier = Modifier
                        .clip(RoundedCornerShape(4.dp))
                        .border(0.5.dp, colors.border, RoundedCornerShape(4.dp)),
                ) {
                    block.v1.forEach { row ->
                        Row {
                            row.cells.forEach { cell ->
                                val align = when (cell.align) {
                                    Align.CENTER -> TextAlign.Center
                                    Align.RIGHT -> TextAlign.End
                                    Align.START, Align.LEFT -> TextAlign.Start
                                }
                                Box(
                                    modifier = Modifier
                                        .widthIn(min = 72.dp, max = 220.dp)
                                        .background(if (row.isHeader) colors.secondaryBackground else Color.Transparent)
                                        .border(0.5.dp, colors.border)
                                        .padding(horizontal = 8.dp, vertical = 6.dp),
                                ) {
                                    InlineTextView(
                                        app = app,
                                        accountId = accountId,
                                        inlines = cell.content,
                                        style = MaterialTheme.typography.bodySmall.copy(
                                            fontWeight = if (row.isHeader) FontWeight.SemiBold else FontWeight.Normal,
                                            color = colors.textPrimary,
                                            textAlign = align,
                                        ),
                                        onOpenLink = onOpenLink,
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }

        is Block.Rule -> HorizontalDivider(color = colors.border, modifier = Modifier.padding(vertical = 4.dp))
        is Block.Images -> ImagesRowView(app, accountId, block.v1, onOpenImage)
        is Block.Video -> {
            Surface(
                color = colors.secondaryBackground,
                shape = RoundedCornerShape(ZooslackTheme.cornerRadius),
                modifier = Modifier.fillMaxWidth().clickable(enabled = onOpenLink != null) { onOpenLink?.invoke(block.url) },
            ) {
                Row(
                    modifier = Modifier.padding(10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Icon(Icons.Outlined.PlayCircle, contentDescription = null, tint = colors.accent, modifier = Modifier.size(28.dp))
                    Column(modifier = Modifier.weight(1f)) {
                        Text("Video attachment", fontWeight = FontWeight.Medium, color = colors.textPrimary)
                        Text(
                            block.url.substringAfterLast('/'),
                            style = MaterialTheme.typography.bodySmall,
                            color = colors.textMuted,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
        is Block.VideoLink -> {
            Box(
                modifier = Modifier
                    .widthIn(max = 260.dp)
                    .height(150.dp)
                    .clip(RoundedCornerShape(ZooslackTheme.cornerRadius))
                    .clickable(enabled = onOpenLink != null) { onOpenLink?.invoke(block.url) },
                contentAlignment = Alignment.Center,
            ) {
                ZooslackAsyncImage(app, accountId, block.preview, Modifier.fillMaxSize(), "Video link")
                Icon(Icons.Outlined.PlayCircle, contentDescription = null, tint = Color.White, modifier = Modifier.size(44.dp))
            }
        }
        is Block.LinkPreview -> {
            Surface(
                color = colors.secondaryBackground,
                shape = RoundedCornerShape(ZooslackTheme.cornerRadius),
                modifier = Modifier.fillMaxWidth().clickable(enabled = onOpenLink != null) { onOpenLink?.invoke(block.url) },
            ) {
                Row(
                    modifier = Modifier.padding(8.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.Top,
                ) {
                    Box(modifier = Modifier.width(3.dp).height(44.dp).background(colors.accent, RoundedCornerShape(2.dp)))
                    Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        val title = block.title
                        if (!title.isNullOrEmpty()) {
                            Text(title, fontWeight = FontWeight.SemiBold, color = colors.accent, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        }
                        val desc = block.description
                        if (!desc.isNullOrEmpty()) {
                            Text(desc, style = MaterialTheme.typography.bodySmall, color = colors.textMuted, maxLines = 3, overflow = TextOverflow.Ellipsis)
                        }
                        Text(block.url, style = MaterialTheme.typography.labelSmall, color = colors.textMuted, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    val img = block.image
                    if (!img.isNullOrEmpty()) {
                        ZooslackAsyncImage(app, accountId, img, Modifier.size(56.dp).clip(RoundedCornerShape(4.dp)))
                    }
                }
            }
        }
        is Block.MathBlock -> {
            Surface(
                color = colors.secondaryBackground,
                shape = RoundedCornerShape(ZooslackTheme.cornerRadius),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Box(modifier = Modifier.horizontalScroll(rememberScrollState()).padding(10.dp)) {
                    Text(
                        text = block.v1,
                        style = MaterialTheme.typography.bodyMedium.copy(
                            fontFamily = FontFamily.Serif,
                            fontStyle = FontStyle.Italic,
                            color = colors.textPrimary,
                        ),
                    )
                }
            }
        }
        is Block.UnknownBlock -> Text(block.v1, style = MaterialTheme.typography.bodySmall, color = colors.textMuted)
    }
}

@Composable
private fun ImagesRowView(
    app: AppModel,
    accountId: Long?,
    images: List<ContentImage>,
    onOpenImage: ((ContentImage) -> Unit)?,
) {
    val colors = ZooslackTheme.colors
    Row(
        modifier = Modifier.horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        images.forEach { image ->
            val w = image.width?.toFloat()
            val h = image.height?.toFloat()
            val (dpW, dpH) = if (w != null && h != null && w > 0f && h > 0f) {
                val scale = minOf(260f / w, 200f / h, 1f)
                maxOf(w * scale, 48f).dp to maxOf(h * scale, 48f).dp
            } else {
                180.dp to 130.dp
            }
            Box(
                modifier = Modifier
                    .size(dpW, dpH)
                    .clip(RoundedCornerShape(ZooslackTheme.cornerRadius))
                    .border(1.dp, colors.border, RoundedCornerShape(ZooslackTheme.cornerRadius))
                    .clickable(enabled = onOpenImage != null) { onOpenImage?.invoke(image) }
                    .semantics { contentDescription = image.alt ?: "Image attachment" },
                contentAlignment = Alignment.Center,
            ) {
                ZooslackAsyncImage(
                    app = app,
                    accountId = accountId,
                    url = image.url,
                    contentDescription = image.alt ?: "Image attachment",
                    scaleType = ImageView.ScaleType.CENTER_CROP,
                    modifier = Modifier.fillMaxSize(),
                )
                if (image.loading) {
                    CircularProgressIndicator(strokeWidth = 2.dp, modifier = Modifier.size(22.dp))
                }
            }
        }
    }
}

@Composable
fun InlineTextView(
    app: AppModel,
    accountId: Long?,
    inlines: List<Inline>,
    style: TextStyle,
    onOpenLink: ((String) -> Unit)? = null,
) {
    val colors = ZooslackTheme.colors
    val emojiMap = remember { mutableMapOf<String, Pair<String, String>>() }
    val annotated = remember(inlines, colors, onOpenLink) {
        emojiMap.clear()
        buildAnnotatedString {
            appendInlines(inlines, colors, onOpenLink, emojiMap)
        }
    }
    val inlineContent = remember(emojiMap.toMap(), accountId) {
        emojiMap.mapValues { (_, pair) ->
            val (url, name) = pair
            InlineTextContent(
                Placeholder(width = 20.sp, height = 20.sp, placeholderVerticalAlign = PlaceholderVerticalAlign.Center),
            ) {
                EmojiView(app = app, accountId = accountId, emoji = null, imageUrl = url, name = name, sizeSp = 18.sp)
            }
        }
    }
    Text(text = annotated, style = style, inlineContent = inlineContent)
}

private fun AnnotatedString.Builder.appendInlines(
    nodes: List<Inline>,
    colors: ZooslackColors,
    onOpenLink: ((String) -> Unit)?,
    emojiMap: MutableMap<String, Pair<String, String>>,
) {
    nodes.forEach { node ->
        when (node) {
            is Inline.Text -> {
                val markStyle = when (node.mark) {
                    Mark.SEARCH_HIT, Mark.ALERT_WORD -> SpanStyle(background = colors.mentionHighlight)
                    Mark.INSERTED -> SpanStyle(background = Color(0x382E7D32))
                    Mark.DELETED -> SpanStyle(background = Color(0x38C62828), textDecoration = TextDecoration.LineThrough)
                    null -> null
                }
                if (markStyle != null) pushStyle(markStyle)
                append(node.text)
                if (markStyle != null) pop()
            }
            is Inline.LineBreak -> append('\n')
            is Inline.Bold -> {
                pushStyle(SpanStyle(fontWeight = FontWeight.Bold))
                appendInlines(node.v1, colors, onOpenLink, emojiMap)
                pop()
            }
            is Inline.Italic -> {
                pushStyle(SpanStyle(fontStyle = FontStyle.Italic))
                appendInlines(node.v1, colors, onOpenLink, emojiMap)
                pop()
            }
            is Inline.Strike -> {
                pushStyle(SpanStyle(textDecoration = TextDecoration.LineThrough))
                appendInlines(node.v1, colors, onOpenLink, emojiMap)
                pop()
            }
            is Inline.Code -> {
                pushStyle(SpanStyle(fontFamily = FontFamily.Monospace, background = colors.secondaryBackground))
                appendInlines(node.v1, colors, onOpenLink, emojiMap)
                pop()
            }
            is Inline.Link -> {
                if (onOpenLink != null) {
                    pushLink(
                        LinkAnnotation.Clickable(
                            tag = node.url,
                            styles = TextLinkStyles(SpanStyle(color = colors.accent, textDecoration = TextDecoration.Underline)),
                            linkInteractionListener = { onOpenLink(node.url) },
                        ),
                    )
                    appendInlines(node.content, colors, onOpenLink, emojiMap)
                    pop()
                } else {
                    pushStyle(SpanStyle(color = colors.accent))
                    appendInlines(node.content, colors, null, emojiMap)
                    pop()
                }
            }
            is Inline.UserMention -> {
                val bg = if (node.silent) colors.secondaryBackground else colors.accent.copy(alpha = 0.16f)
                val uid = node.userId
                if (onOpenLink != null && uid != null) {
                    pushLink(
                        LinkAnnotation.Clickable(
                            tag = "$PERSON_LINK_PREFIX$uid",
                            styles = TextLinkStyles(SpanStyle(color = colors.accent, background = bg)),
                            linkInteractionListener = { onOpenLink("$PERSON_LINK_PREFIX$uid") },
                        ),
                    )
                    append(" ${node.text} ")
                    pop()
                } else {
                    pushStyle(SpanStyle(color = colors.accent, background = bg))
                    append(" ${node.text} ")
                    pop()
                }
            }
            is Inline.GroupMention -> {
                val bg = if (node.silent) colors.secondaryBackground else colors.accent.copy(alpha = 0.16f)
                pushStyle(SpanStyle(color = colors.accent, background = bg))
                append(" ${node.text} ")
                pop()
            }
            is Inline.WildcardMention -> {
                pushStyle(SpanStyle(fontWeight = FontWeight.Bold, background = colors.mentionHighlight))
                append(" ${node.text} ")
                pop()
            }
            is Inline.UnicodeEmoji -> append(node.emoji)
            is Inline.CustomEmoji -> {
                val id = "emoji_${emojiMap.size}"
                emojiMap[id] = node.url to node.text
                appendInlineContent(id = id, alternateText = node.text)
            }
            is Inline.InlineImage -> {}
            is Inline.Time -> {
                pushStyle(SpanStyle(background = colors.secondaryBackground))
                append(" \uD83D\uDD52 ${localTimeText(node.seconds)} ")
                pop()
            }
            is Inline.Math -> {
                pushStyle(SpanStyle(fontFamily = FontFamily.Serif, fontStyle = FontStyle.Italic, background = colors.secondaryBackground))
                append(node.v1)
                pop()
            }
            is Inline.UnknownInline -> append(node.v1)
        }
    }
}

private fun buildCodeAnnotated(spans: List<CodeSpan>, colors: ZooslackColors): AnnotatedString = buildAnnotatedString {
    spans.forEach { span ->
        val fg = when (span.style) {
            CodeStyle.KEYWORD -> if (colors.isDark) Color(0xFFC792EA) else Color(0xFF8959A8)
            CodeStyle.FUNCTION, CodeStyle.TYPE -> colors.accent
            CodeStyle.STRING -> if (colors.isDark) Color(0xFF81C784) else Color(0xFF2E7D32)
            CodeStyle.NUMBER -> Color(0xFFE65100)
            CodeStyle.COMMENT -> colors.textMuted
            CodeStyle.ERROR -> Color.Red
            else -> colors.textPrimary
        }
        val bg = when {
            span.mark != null -> colors.mentionHighlight
            span.style == CodeStyle.INSERTED -> Color(0x382E7D32)
            span.style == CodeStyle.DELETED -> Color(0x38C62828)
            else -> Color.Unspecified
        }
        pushStyle(SpanStyle(color = fg, background = bg))
        append(span.text)
        pop()
    }
}

@Composable
fun ImageLightboxDialog(
    app: AppModel,
    accountId: Long,
    image: ContentImage,
    onDismiss: () -> Unit,
) {
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Box(modifier = Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.94f))) {
            ZooslackAsyncImage(
                app = app,
                accountId = accountId,
                url = imageFullUrl(image),
                contentDescription = image.alt ?: "Image",
                scaleType = ImageView.ScaleType.FIT_CENTER,
                modifier = Modifier.fillMaxSize().padding(16.dp),
            )
            IconButton(
                onClick = onDismiss,
                modifier = Modifier.align(Alignment.TopEnd).padding(16.dp),
            ) {
                Icon(Icons.Outlined.Close, contentDescription = "Close", tint = Color.White)
            }
        }
    }
}

@Composable
fun PollCardView(app: AppModel, accountId: Long, messageId: ULong, poll: Poll) {
    val colors = ZooslackTheme.colors
    val scope = rememberCoroutineScope()
    var newOption by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }

    Surface(
        color = colors.secondaryBackground,
        shape = RoundedCornerShape(ZooslackTheme.cornerRadius),
        border = BorderStroke(1.dp, colors.border),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(modifier = Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(poll.question.ifBlank { "Poll" }, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold, color = colors.textPrimary)
            poll.options.forEach { opt ->
                Surface(
                    color = colors.contentBackground,
                    shape = RoundedCornerShape(6.dp),
                    modifier = Modifier.fillMaxWidth().clickable {
                        scope.launch {
                            try {
                                app.core.vote(accountId, messageId, opt)
                                error = null
                            } catch (e: Throwable) {
                                error = describeError(e)
                            }
                        }
                    },
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 10.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Icon(
                            if (opt.mine) Icons.Outlined.CheckBox else Icons.Outlined.CheckBoxOutlineBlank,
                            contentDescription = null,
                            tint = if (opt.mine) colors.accent else colors.textMuted,
                            modifier = Modifier.size(20.dp),
                        )
                        Text(opt.text, modifier = Modifier.weight(1f), color = colors.textPrimary)
                        Text(opt.voters.size.toString(), style = MaterialTheme.typography.labelMedium, color = colors.textMuted)
                    }
                }
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = newOption,
                    onValueChange = { newOption = it },
                    placeholder = { Text("Add option…") },
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                )
                Button(
                    enabled = newOption.isNotBlank(),
                    onClick = {
                        val trimmed = newOption.trim()
                        scope.launch {
                            try {
                                app.core.addPollOption(accountId, messageId, poll, trimmed)
                                newOption = ""
                                error = null
                            } catch (e: Throwable) {
                                error = describeError(e)
                            }
                        }
                    },
                ) { Text("Add") }
            }
            if (error != null) Text(error!!, style = MaterialTheme.typography.labelSmall, color = colors.badge)
        }
    }
}

@Composable
fun TodoCardView(app: AppModel, accountId: Long, messageId: ULong, todo: TodoList) {
    val colors = ZooslackTheme.colors
    val scope = rememberCoroutineScope()
    var newTask by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }

    Surface(
        color = colors.secondaryBackground,
        shape = RoundedCornerShape(ZooslackTheme.cornerRadius),
        border = BorderStroke(1.dp, colors.border),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(modifier = Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(todo.title, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold, color = colors.textPrimary)
            todo.tasks.forEach { task ->
                Row(
                    modifier = Modifier.fillMaxWidth().clickable {
                        scope.launch {
                            try {
                                app.core.toggleTodo(accountId, messageId, task.key)
                                error = null
                            } catch (e: Throwable) {
                                error = describeError(e)
                            }
                        }
                    }.padding(vertical = 4.dp),
                    verticalAlignment = Alignment.Top,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(
                        if (task.completed) Icons.Outlined.CheckCircle else Icons.Outlined.RadioButtonUnchecked,
                        contentDescription = null,
                        tint = if (task.completed) Color(0xFF2E7D32) else colors.textMuted,
                        modifier = Modifier.size(20.dp),
                    )
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            task.task,
                            textDecoration = if (task.completed) TextDecoration.LineThrough else TextDecoration.None,
                            color = if (task.completed) colors.textMuted else colors.textPrimary,
                        )
                        if (task.desc.isNotEmpty()) {
                            Text(task.desc, style = MaterialTheme.typography.bodySmall, color = colors.textMuted)
                        }
                    }
                }
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = newTask,
                    onValueChange = { newTask = it },
                    placeholder = { Text("New task…") },
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                )
                Button(
                    enabled = newTask.isNotBlank(),
                    onClick = {
                        val trimmed = newTask.trim()
                        scope.launch {
                            try {
                                app.core.addTodoTask(accountId, messageId, todo, trimmed, "")
                                newTask = ""
                                error = null
                            } catch (e: Throwable) {
                                error = describeError(e)
                            }
                        }
                    },
                ) { Text("Add") }
            }
            if (error != null) Text(error!!, style = MaterialTheme.typography.labelSmall, color = colors.badge)
        }
    }
}
