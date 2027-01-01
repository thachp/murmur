package io.github.thachp.murmur

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

private class Part(val names: List<String>, val license: String, val text: String)

/** Who made what's in here, and on what terms. The list is made by licenses/make.py and shared with the iPhone. */
@Composable
fun Licenses(close: () -> Unit) {
    val c = LocalContext.current
    val all by produceState<Pair<List<Part>, List<Part>>?>(null) {
        value = withContext(Dispatchers.IO) {
            fun parts(a: JSONArray) = (0 until a.length()).map(a::getJSONObject).filter { "a" in it.getString("on") }.map { o -> Part(o.getJSONArray("names").let { n -> List(n.length(), n::getString) }, o.getString("license"), o.getString("text")) }
            JSONObject(c.assets.open("licenses.json").bufferedReader().readText()).let { parts(it.getJSONArray("main")) to parts(it.getJSONArray("rest")) }
        }
    }
    var open by remember { mutableStateOf<Part?>(null) }
    Over("Licenses", close, leave = "Back") {
        LazyColumn(Modifier.fillMaxSize().padding(horizontal = 8.dp)) {
            all?.let { (main, rest) ->
                items(main) { p -> Row(p, p.names[0]) { open = p } }
                item { Say("Everything else", 18, bold = true, modifier = Modifier.padding(start = 16.dp, top = 20.dp, bottom = 6.dp).semantics { heading() }) }
                items(rest) { p -> Row(p, if (p.names.size < 4) p.names.joinToString(", ") else "${p.names[0]}, ${p.names[1]} and ${p.names.size - 2} more") { open = p } }
            }
        }
    }
    open?.let { p ->
        // In pieces, as some are very long.
        val pieces = remember(p) { (if (p.names.size > 1) listOf(p.names.joinToString(", ")) else listOf()) + p.text.split("\n\n") }
        Over(p.license, { open = null }, leave = "Back") { SelectionContainer { LazyColumn(Modifier.fillMaxSize().padding(horizontal = 20.dp)) { items(pieces) { Say(it, 14, Quiet, modifier = Modifier.padding(vertical = 6.dp)) } } } }
    }
}
@Composable
private fun Row(p: Part, name: String, tap: () -> Unit) = Column(Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = tap).padding(horizontal = 16.dp, vertical = 10.dp)) { Say(name, 16); Say(p.license, 14, Quiet) }
