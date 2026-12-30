package com.zooslack.app.content

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.zooslack.app.AppModel
import com.zooslack.app.ZooslackTheme
import com.zooslack.core.Align
import com.zooslack.core.Block
import com.zooslack.core.CodeSpan
import com.zooslack.core.CodeStyle
import com.zooslack.core.ContentImage
import com.zooslack.core.Inline
import com.zooslack.core.Mark
import com.zooslack.core.Poll
import com.zooslack.core.PollOption
import com.zooslack.core.TableCell
import com.zooslack.core.TableRow
import com.zooslack.core.TodoList
import com.zooslack.core.TodoTask

/** Offline showcase of every content node, poll, and to-do list. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ContentGalleryScreen(app: AppModel, onClose: () -> Unit) {
    val colors = ZooslackTheme.colors
    Scaffold(
        containerColor = colors.contentBackground,
        topBar = {
            TopAppBar(
                title = { Text("Content Gallery") },
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = colors.contentBackground,
                    titleContentColor = colors.textPrimary,
                ),
                actions = {
                    TextButton(onClick = onClose) { Text("Done") }
                },
            )
        },
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .verticalScroll(rememberScrollState())
                .padding(16.dp)
                .testTag("content_gallery"),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            GallerySamples.messages.forEach { (name, blocks) ->
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(name, style = MaterialTheme.typography.labelSmall, color = colors.textMuted)
                    MessageContentView(app = app, accountId = null, blocks = blocks)
                }
            }
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text("poll", style = MaterialTheme.typography.labelSmall, color = colors.textMuted)
                PollCardView(app = app, accountId = 0L, messageId = 0uL, poll = GallerySamples.poll)
            }
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text("to-do list", style = MaterialTheme.typography.labelSmall, color = colors.textMuted)
                TodoCardView(app = app, accountId = 0L, messageId = 0uL, todo = GallerySamples.todo)
            }
        }
    }
}

private object GallerySamples {
    private fun txt(value: String, mark: Mark? = null) = Inline.Text(value, mark)
    private fun para(value: String) = Block.Paragraph(listOf(txt(value)))
    private fun img(alt: String? = null, w: UInt? = null, h: UInt? = null, loading: Boolean = false) =
        ContentImage("https://example.com/image.png", null, w, h, false, loading, alt)

    private val quote = Block.Quote(listOf(para("Said once."), Block.Quote(listOf(para("Said twice.")))))

    val messages: List<Pair<String, List<Block>>> = listOf(
        "text" to listOf(
            Block.Paragraph(
                listOf(
                    txt("Plain, "), Inline.Bold(listOf(txt("bold"))), txt(", "),
                    Inline.Italic(listOf(txt("italic"))), txt(", "),
                    Inline.Bold(listOf(Inline.Italic(listOf(txt("both"))))), txt(", "),
                    Inline.Strike(listOf(txt("gone"))), txt(", "),
                    Inline.Code(listOf(txt("let code = 1;"))), txt(" and a "),
                    Inline.Link("https://example.com/page", listOf(txt("link"))), txt("."), Inline.LineBreak,
                    txt("Tiếng Việt, 中文, العربية."),
                ),
            ),
            Block.Paragraph(
                listOf(
                    txt("A "), txt("search hit", Mark.SEARCH_HIT), txt(" and "),
                    txt("alert word", Mark.ALERT_WORD), txt(", "),
                    txt("inserted", Mark.INSERTED), txt(" and "),
                    txt("deleted", Mark.DELETED), txt(". "),
                    Inline.Time(1_798_453_980L, "2026-12-28T17:33:00+07:00"),
                ),
            ),
        ),
        "mentions and emoji" to listOf(
            Block.Paragraph(
                listOf(
                    Inline.UserMention(9uL, false, "@Bob"), txt(" "),
                    Inline.UserMention(9uL, true, "Bob"), txt(" "),
                    Inline.GroupMention(4uL, false, "@design"), txt(" "),
                    Inline.WildcardMention("@all"), txt(" "),
                    Inline.UnicodeEmoji("\uD83C\uDF89", ":tada:"), txt(" "),
                    Inline.CustomEmoji("https://example.com/zulip.png", ":zulip:"),
                ),
            ),
        ),
        "headings" to (1..6).map { Block.Heading(it.toUByte(), listOf(txt("Heading $it"))) },
        "lists" to listOf(
            Block.ListBlock(
                null,
                listOf(
                    listOf(para("first")),
                    listOf(para("second"), Block.ListBlock(null, listOf(listOf(para("inner"))))),
                ),
            ),
            Block.ListBlock(9u, listOf(listOf(para("nine")), listOf(para("ten")))),
        ),
        "quote" to listOf(quote),
        "code" to listOf(
            Block.CodeBlock(
                "Python",
                listOf(
                    CodeSpan("# comment\n", CodeStyle.COMMENT, null),
                    CodeSpan("def", CodeStyle.KEYWORD, null),
                    CodeSpan(" greet", CodeStyle.FUNCTION, null),
                    CodeSpan("(name: ", CodeStyle.PLAIN, null),
                    CodeSpan("str", CodeStyle.TYPE, null),
                    CodeSpan("): return ", CodeStyle.PLAIN, null),
                    CodeSpan("\"hello\"", CodeStyle.STRING, null),
                    CodeSpan(" + ", CodeStyle.OPERATOR, null),
                    CodeSpan("42", CodeStyle.NUMBER, null),
                ),
            ),
            Block.CodeBlock(
                "Diff",
                listOf(
                    CodeSpan("-old\n", CodeStyle.DELETED, null),
                    CodeSpan("+new", CodeStyle.INSERTED, null),
                ),
            ),
        ),
        "spoilers" to listOf(
            Block.Spoiler(listOf(Block.Paragraph(listOf(txt("The end")))), listOf(para("It was a dream."), quote)),
            Block.Spoiler(emptyList(), listOf(para("No header."))),
        ),
        "table" to listOf(
            Block.Table(
                listOf(
                    TableRow(true, listOf(TableCell(Align.LEFT, listOf(txt("Col"))), TableCell(Align.RIGHT, listOf(txt("Val"))))),
                    TableRow(false, listOf(TableCell(Align.LEFT, listOf(txt("Alpha"))), TableCell(Align.RIGHT, listOf(txt("1,000"))))),
                ),
            ),
        ),
        "rule" to listOf(para("above"), Block.Rule, para("below")),
        "images" to listOf(
            Block.Images(listOf(img(w = 1920u, h = 1080u), img("a tall one", 300u, 600u), img(loading = true))),
            Block.Paragraph(listOf(txt("Inline "), Inline.InlineImage(img("inline", 200u, 60u)), txt(" image."))),
        ),
        "videos" to listOf(
            Block.Video("https://example.com/user_uploads/1/holiday.mp4"),
            Block.VideoLink("https://youtu.be/x", "https://example.com/x.jpg"),
        ),
        "link previews" to listOf(
            Block.LinkPreview("https://example.com/article", "https://example.com/a.png", "An article", "Summary text."),
        ),
        "math" to listOf(
            Block.Paragraph(listOf(txt("where "), Inline.Math("x^2 + y^2 = r^2"), txt(" holds"))),
            Block.MathBlock("\\int_0^1 \\frac{x}{2}\\,dx = \\frac{1}{4}"),
        ),
        "unknown" to listOf(
            Block.Paragraph(listOf(txt("before "), Inline.UnknownInline("something new"), txt(" after"))),
            Block.UnknownBlock("a whole new block"),
        ),
    )

    val poll = Poll(
        "Lunch?",
        listOf(
            PollOption("a", "Pho", listOf("Alice", "Bob"), true),
            PollOption("b", "Pizza", emptyList(), false),
        ),
        false,
        1u,
    )

    val todo = TodoList(
        "Release",
        listOf(
            TodoTask("a", "Write notes", "In both languages", false),
            TodoTask("b", "Fix the build", "", true),
        ),
        false,
        1u,
    )
}
