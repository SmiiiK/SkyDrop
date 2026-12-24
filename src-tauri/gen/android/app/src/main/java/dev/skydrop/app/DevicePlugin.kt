package dev.skydrop.app

import android.app.Activity
import android.app.DownloadManager
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.media.MediaScannerConnection
import android.net.Uri
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.os.PersistableBundle
import android.os.SystemClock
import android.provider.OpenableColumns
import android.provider.Settings
import android.system.Os
import android.system.OsConstants
import android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
import android.webkit.WebView
import androidx.activity.result.ActivityResult
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.IntentCompat
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.util.Locale
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors

@InvokeArg class StartArgs { lateinit var events: Channel }
@InvokeArg class OpenArgs { lateinit var uri: String }
@InvokeArg class PathsArgs { var paths: List<String> = emptyList() }
@InvokeArg class TextArgs { lateinit var text: String }
@InvokeArg class WorkArgs { var work: String = "none" }

/** Tout ce que seul Android sait faire. Le reste est dans le moteur, commun à tous. */
@TauriPlugin
class DevicePlugin(private val activity: Activity) : Plugin(activity) {
  private var events: Channel? = null
  private val background = Executors.newCachedThreadPool()
  private val main = Handler(Looper.getMainLooper())
  private var multicast: WifiManager.MulticastLock? = null
  private var hiddenAt = 0L
  /** Copies de fichiers qu'une autre app ne prête que comme un flux. */
  private val copies = ConcurrentHashMap<String, File>()
  private val lent get() = File(activity.cacheDir, "lent")

  override fun load(webView: WebView) {
    lent.deleteRecursively()
    multicast = (activity.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager)
      ?.createMulticastLock("SkyDrop:discovery")?.apply { setReferenceCounted(false) }
    runCatching { multicast?.acquire() }
  }

  @Command
  fun about(invoke: Invoke) {
    invoke.resolve(JSObject().apply {
      put("name", Settings.Global.getString(activity.contentResolver, "device_name") ?: Build.MODEL)
      put("language", Locale.getDefault().toLanguageTag())
      @Suppress("DEPRECATION")
      put("downloads", Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS).path)
    })
  }

  /** Le moteur est prêt à entendre la suite, à commencer par ce qui nous a lancés. */
  @Command
  fun start(invoke: Invoke) {
    events = invoke.parseArgs(StartArgs::class.java).events
    invoke.resolve()
    // Rouverte depuis les apps récentes, l'activité rejoue un vieux partage.
    if (activity.intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY == 0) shared(activity.intent)
  }

  // ---- Vie de l'app ----------------------------------------------------------

  override fun onResume(activity: AppCompatActivity) {
    runCatching { multicast?.acquire() }
    if (hiddenAt == 0L) return
    val away = (SystemClock.elapsedRealtime() - hiddenAt) / 1000
    hiddenAt = 0
    say("shown") { put("away", away) }
  }

  override fun onStop(activity: AppCompatActivity) {
    hiddenAt = SystemClock.elapsedRealtime()
    runCatching { multicast?.release() }
    say("hidden") {}
  }

  override fun onNewIntent(intent: Intent) {
    activity.intent = intent
    shared(intent)
  }

  private fun say(kind: String, fill: JSObject.() -> Unit) {
    events?.send(JSObject().apply { put("kind", kind); fill() })
  }

  /** `active` : ne pas s'endormir ; `waiting` : encore dix minutes, au cas où ; `none` : fini. */
  @Command
  fun work(invoke: Invoke) {
    val work = invoke.parseArgs(WorkArgs::class.java).work
    main.removeCallbacks(rest)
    if (work == "active") activity.window.addFlags(FLAG_KEEP_SCREEN_ON) else activity.window.clearFlags(FLAG_KEEP_SCREEN_ON)
    when (work) {
      "none" -> rest.run()
      "waiting" -> main.postDelayed(rest, 600_000)
      else -> TransferService.run(activity, true)
    }
    invoke.resolve()
  }

  private val rest = Runnable { TransferService.run(activity, false) }

  // ---- Fichiers à envoyer ------------------------------------------------------

  @Command
  fun pick(invoke: Invoke) {
    val intent = Intent(Intent.ACTION_OPEN_DOCUMENT)
      .addCategory(Intent.CATEGORY_OPENABLE)
      .setType("*/*")
      .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
    try {
      startActivityForResult(invoke, intent, "picked")
    } catch (e: Exception) {
      invoke.reject(e.message ?: "pick")
    }
  }

  @ActivityCallback
  fun picked(invoke: Invoke, result: ActivityResult) {
    val data = result.data.takeIf { result.resultCode == Activity.RESULT_OK }
    val many = data?.clipData?.let { c -> (0 until c.itemCount).mapNotNull { c.getItemAt(it).uri } }
    resolveNamed(many ?: listOfNotNull(data?.data)) { invoke.resolve(JSObject().put("files", it)) }
  }

  private fun shared(intent: Intent) {
    val uris = when (intent.action) {
      Intent.ACTION_SEND -> listOfNotNull(IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java))
      Intent.ACTION_SEND_MULTIPLE ->
        IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java).orEmpty().filterNotNull()
      else -> return
    }
    val text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()
    // Une seule fois, même si l'activité nous montre à nouveau cette demande.
    activity.intent = Intent(Intent.ACTION_MAIN)
    // Seulement ce qui est prêté : un chemin pourrait désigner nos propres fichiers.
    val safe = uris.filter { it.scheme == "content" && it.authority?.startsWith(activity.packageName) != true }
    if (safe.isEmpty()) {
      if (!text.isNullOrBlank() && uris.isEmpty()) say("shared") { put("files", JSArray()); put("text", text) }
      return
    }
    resolveNamed(safe) { files -> say("shared") { put("files", files) } }
  }

  /** Demander un nom peut prendre du temps, si le fichier est dans un cloud. */
  private fun resolveNamed(uris: List<Uri>, done: (JSArray) -> Unit) = background.execute {
    val files = JSArray()
    for (uri in uris) files.put(JSObject().put("uri", uri.toString()).put("name", nameOf(uri)))
    main.post { done(files) }
  }

  private fun nameOf(uri: Uri): String {
    val name = runCatching {
      activity.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
        if (it.moveToFirst()) it.getString(0) else null
      }
    }.getOrNull()
    return name?.takeIf { it.isNotBlank() } ?: uri.lastPathSegment?.substringAfterLast('/')?.takeIf { it.isNotBlank() } ?: "SkyDrop"
  }

  /** Donne au moteur un descripteur dont il devient propriétaire. */
  @Command
  fun open(invoke: Invoke) {
    val key = invoke.parseArgs(OpenArgs::class.java).uri
    background.execute {
      try {
        invoke.resolve(JSObject().put("fd", openRegular(key).detachFd()))
      } catch (e: Throwable) {
        invoke.reject(e.toString())
      }
    }
  }

  private fun openRegular(key: String): ParcelFileDescriptor {
    copies[key]?.let { return read(it) }
    val uri = Uri.parse(key)
    val fd = activity.contentResolver.openFileDescriptor(uri, "r") ?: throw java.io.FileNotFoundException(key)
    if (OsConstants.S_ISREG(Os.fstat(fd.fileDescriptor).st_mode)) return fd
    // Un simple flux : ni taille, ni retour en arrière. On le recopie d'abord.
    lent.mkdirs()
    val copy = File.createTempFile("f", null, lent)
    try {
      ParcelFileDescriptor.AutoCloseInputStream(fd).use { from -> copy.outputStream().use { from.copyTo(it, 1 shl 18) } }
    } catch (e: Throwable) {
      copy.delete()
      throw e
    }
    copies[key] = copy
    return read(copy)
  }

  private fun read(f: File) = ParcelFileDescriptor.open(f, ParcelFileDescriptor.MODE_READ_ONLY)

  // ---- Fichiers reçus ------------------------------------------------------------

  /** Pour que les photos apparaissent tout de suite dans la galerie. */
  @Command
  fun scan(invoke: Invoke) {
    val paths = invoke.parseArgs(PathsArgs::class.java).paths
    invoke.resolve()
    background.execute {
      val files = paths.flatMap { p -> File(p).walkTopDown().filter { it.isFile }.map { it.path }.toList() }
      if (files.isNotEmpty()) MediaScannerConnection.scanFile(activity.applicationContext, files.toTypedArray(), null, null)
    }
  }

  /** Le dossier Téléchargements, dans l'app de fichiers du téléphone. */
  @Command
  fun reveal(invoke: Invoke) {
    val folder = Uri.parse("content://com.android.externalstorage.documents/document/primary%3ADownload")
    val ways = listOf(
      Intent(Intent.ACTION_VIEW).setDataAndType(folder, "vnd.android.document/directory"),
      Intent(DownloadManager.ACTION_VIEW_DOWNLOADS),
    )
    ways.any { way -> runCatching { activity.startActivity(way.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }.isSuccess }
    invoke.resolve()
  }

  // ---- Presse-papiers --------------------------------------------------------------

  private val clipboard get() = activity.getSystemService(ClipboardManager::class.java)

  @Command
  fun paste(invoke: Invoke) {
    val item = runCatching { clipboard.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0) }.getOrNull()
    invoke.resolve(JSObject().put("text", item?.text?.toString() ?: ""))
  }

  @Command
  fun copy(invoke: Invoke) {
    val clip = ClipData.newPlainText("SkyDrop", invoke.parseArgs(TextArgs::class.java).text)
    // Peut-être un mot de passe : Android ne l'affichera pas en clair.
    val secret = if (Build.VERSION.SDK_INT >= 33) ClipDescription.EXTRA_IS_SENSITIVE else "android.content.extra.IS_SENSITIVE"
    clip.description.extras = PersistableBundle().apply { putBoolean(secret, true) }
    runCatching { clipboard.setPrimaryClip(clip) }.fold({ invoke.resolve() }, { invoke.reject(it.toString()) })
  }
}
