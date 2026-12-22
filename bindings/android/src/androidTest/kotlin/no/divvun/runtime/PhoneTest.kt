package no.divvun.runtime

import android.content.res.AssetManager
import android.os.SystemClock
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.util.Optional
import java.util.concurrent.Callable
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/**
 * The Android package as an app uses it, on a device or emulator, with the
 * bundles in `bindings/fixtures`: `./x test-android` runs these. What the
 * binding does on every platform is tested in `bindings/java`.
 */
@RunWith(AndroidJUnit4::class)
class PhoneTest {
    private val files = File(InstrumentationRegistry.getInstrumentation().targetContext.filesDir, "fixtures")
    private val box = File(files, "proofing.pkt.box").path
    private val member = "share/divvun/proofing/se.drb"

    @Before
    fun unpackTheFixtures() {
        files.deleteRecursively()
        copy(InstrumentationRegistry.getInstrumentation().context.assets, "")
    }

    private fun copy(assets: AssetManager, path: String) {
        for (name in assets.list(path).orEmpty()) {
            val asset = if (path.isEmpty()) name else "$path/$name"
            if (assets.list(asset).isNullOrEmpty()) {
                val file = File(files, asset)
                file.parentFile?.mkdirs()
                assets.open(asset).use { from -> file.outputStream().use(from::copyTo) }
            } else {
                copy(assets, asset)
            }
        }
    }

    // [spec:drt:def:mobile.android+1/test]
    // [spec:drt:req:mobile.modules+1/test]
    // [spec:drt:req:java.json/test]
    @Test
    fun theSpellerInAPackagesBoxSuggests() {
        val output = Bundle.fromBox(box, member, "speller").use { it.run("viesu") }
        val word = (output.json() as List<*>).first() as Map<*, *>
        assertEquals("viesu", word["word"])
        assertEquals(0, word["index"])
        val suggestion = (word["suggestions"] as List<*>).first() as Map<*, *>
        assertEquals("viessu", suggestion["value"])
        assertTrue("${suggestion["weight"]}", suggestion["weight"] is Number)
    }

    // [spec:drt:def:mobile.android+1/test]
    /**
     * The bundle's default pipeline cannot load, for want of its grammar or of
     * the module that runs it, and nothing but naming it finds that out.
     */
    @Test
    fun onlyTheNamedPipelineIsLoaded() {
        Bundle.fromBox(box, member, "speller").close()
        assertThrows(DivvunRuntimeException::class.java) { Bundle.fromBox(box, member) }
        val absent = assertThrows(DivvunRuntimeException::class.java) { Bundle.fromBox(box, member, "absent") }
        assertTrue(absent.message, absent.message!!.contains("Pipeline 'absent' not found"))
    }

    // [spec:drt:def:mobile.android+1/test]
    @Test
    fun aSpellerChecksOnTwoThreads() {
        val word = """{"index": 0, "word": "viesu", "is_correct": false, "suggestions": [{"value": "viessu", "weight": 1.5}]}"""
        // `echo` gives its input back: what a speller's pipeline would give.
        val speller = Bundle.fromBox(box, member, "echo").use { Speller(it, Speller.Suggestions.INCORRECT) }
        val threads = Executors.newFixedThreadPool(2)
        speller.use {
            val checks = (0 until 100).map { threads.submit(Callable { speller.check("[$word]").single() }) }
            val answers = (0 until 100).map { threads.submit(Callable { speller.isCorrect("[$word]") }) }
            for (check in checks) {
                val found = check.get(10, TimeUnit.SECONDS)
                assertEquals("viesu", found.word())
                assertEquals(listOf("viessu"), found.suggestions().map { it.value() })
                assertEquals(1.5f, found.suggestions().single().weight())
            }
            answers.forEach { assertFalse(it.get(10, TimeUnit.SECONDS)) }
            assertThrows(DivvunRuntimeException::class.java) { speller.check("not JSON") }
        }
        threads.shutdown()
    }

    // [spec:drt:def:mobile.android+1/test]
    @Test
    fun theLatestInputReplacesTheOneBefore() {
        val threads = Executors.newFixedThreadPool(2)
        // Its first output comes ten seconds after the input.
        val pipeline = Bundle.fromPath(File(files, "trickle").path).use { it.create() }
        pipeline.use {
            val first = threads.submit(Callable { pipeline.forwardLatest("b") })
            SystemClock.sleep(300)
            val second = threads.submit(Callable { pipeline.forwardLatest("bo") })
            assertEquals(Optional.empty<PipelineResponse>(), first.get(5, TimeUnit.SECONDS))
            SystemClock.sleep(300)
            pipeline.cancel()
            assertEquals(Optional.empty<PipelineResponse>(), second.get(5, TimeUnit.SECONDS))
        }
        threads.shutdown()
    }

    // [spec:drt:def:mobile.notices.list/test]
    @Test
    fun thePackageListsItsNotices() {
        val notices = Notice.all()
        assertTrue("${notices.size}", notices.size > 100)
        for (notice in notices) {
            assertFalse(notice.name(), notice.text().isEmpty() || notice.licence().isEmpty())
        }
        assertEquals(notices.size, notices.distinctBy { it.name() to it.version() }.size)
        val named = notices.associateBy { it.name() }
        for (name in listOf("divvun-runtime", "Rust standard library", "XZ Utils (liblzma)", "Java Native Access (JNA)")) {
            assertTrue(name, named.getValue(name).version().isPresent)
        }
        assertEquals("BSD-3-Clause", named.getValue("Zstandard").licence())
        assertFalse(named.getValue("libffi (in JNA)").version().isPresent)
    }

    // [spec:drt:def:mobile.android+1/test]
    @Test
    fun theWordAtTheCursor() {
        val words = CursorContext.at("Mun lean oaidnán bo", "azu ja guoli.")
        assertEquals("boazu", words.current())
        assertEquals("oaidnán", words.firstBefore().get())
        assertEquals("ja", words.firstAfter().get())
        assertFalse(CursorContext.at("", "").firstBefore().isPresent)
    }

    // [spec:drt:req:java.close-unmaps/test]
    @Test
    fun aClosedSpellerLeavesItsBoxUnmapped() {
        // The app's directory has several paths, so the maps are known by the file's name.
        fun maps() = File("/proc/self/maps").readLines().count { it.endsWith("/proofing.pkt.box") }
        val held = Bundle.fromBox(box, member, "speller")
        val one = maps()
        assertTrue("$one maps", one > 0)
        repeat(20) {
            Bundle.fromBox(box, member, "speller").use { bundle -> Speller(bundle).close() }
        }
        assertEquals(one, settled(one, ::maps))
        held.close()
        assertEquals(0, settled(0, ::maps))
    }

    /** `count` once it is `wanted`, or after five seconds: a stopped pipeline's stages end on their own threads. */
    private fun settled(wanted: Int, count: () -> Int): Int {
        val end = SystemClock.uptimeMillis() + 5_000
        while (count() != wanted && SystemClock.uptimeMillis() < end) {
            SystemClock.sleep(20)
        }
        return count()
    }

    // [spec:drt:req:java.json/test]
    @Test
    fun jsonReadsAndWritesAsTheDesktopPackageDoes() {
        fun json(text: String) = PipelineResponse(text.toByteArray()).json()
        assertEquals(
            mapOf("a" to listOf(1, 3_000_000_000L, 1.5, true, null, "č\n")),
            json("""{"a": [1, 3000000000, 1.5, true, null, "č\n"]}"""),
        )
        assertEquals("a", json("\"a\""))
        assertEquals(null, json("null"))
        for (text in listOf("", "x", "'a'", "[1", "[1] 2", "{a: 1}", "1, 2")) {
            assertThrows(text, DivvunRuntimeException::class.java) { json(text) }
        }
        assertEquals(listOf(1), PipelineResponse("[1]".toByteArray()).json(List::class.java))
        assertThrows(DivvunRuntimeException::class.java) { PipelineResponse("[1]".toByteArray()).json(Map::class.java) }

        val value = mapOf("a" to listOf(1, 2.5, "č\"", true, null), "b" to emptyMap<String, Any>())
        assertEquals(value, json(Json.write("value", value)))
        assertThrows(IllegalArgumentException::class.java) { Json.write("value", mapOf("a" to Any())) }
        assertThrows(IllegalArgumentException::class.java) { Json.write("value", Double.NaN) }
    }
}
