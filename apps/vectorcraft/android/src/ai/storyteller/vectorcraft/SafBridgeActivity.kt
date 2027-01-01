package ai.storyteller.vectorcraft

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.Settings

/**
 * The Storage Access Framework bridge: runs the system document picker on the UI thread and hands
 * its answer back to the Rust engine through [nativeOnResult].
 *
 * A `NativeActivity` never receives `onActivityResult`, so this transparent Activity does the pick
 * on its own behalf; Rust starts it through the static [start]. The chosen URI is made persistable
 * at once, so it stays readable and writable after a restart.
 *
 * Rust -> Kotlin: [start] (request id; kind 0 open, 1 open many, 2 save, 3 tree; MIME filter;
 * suggested title for a save; initial folder URI).
 * Kotlin -> Rust: [nativeOnResult] (request id, ok, URIs, display names, error).
 */
class SafBridgeActivity : Activity() {

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (intent == null) {
            finish()
            return
        }
        val requestId = intent.getIntExtra(EXTRA_REQUEST_ID, -1)
        val kind = intent.getIntExtra(EXTRA_KIND, KIND_OPEN)
        val mime = intent.getStringExtra(EXTRA_MIME) ?: "*/*"
        val title = intent.getStringExtra(EXTRA_TITLE) ?: ""
        val initialUri = intent.getStringExtra(EXTRA_INITIAL_URI) ?: ""
        if (requestId < 0) {
            finish()
            return
        }
        pendingId = requestId
        val action = when (kind) {
            KIND_SAVE -> Intent.ACTION_CREATE_DOCUMENT
            KIND_TREE -> Intent.ACTION_OPEN_DOCUMENT_TREE
            else -> Intent.ACTION_OPEN_DOCUMENT
        }
        val pick = Intent(action).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = if (mime.isNotEmpty()) mime else "*/*"
            if (kind == KIND_OPEN_MANY) {
                putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
            }
            if (kind == KIND_SAVE) {
                if (title.isNotEmpty()) putExtra(Intent.EXTRA_TITLE, title)
                addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION or Intent.FLAG_GRANT_READ_URI_PERMISSION)
            } else {
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
            if (kind != KIND_TREE && initialUri.isNotEmpty()) {
                try {
                    putExtra("android.provider.extra.INITIAL_URI", Uri.parse(initialUri))
                } catch (_: Exception) {
                }
            }
        }
        try {
            @Suppress("DEPRECATION")
            startActivityForResult(pick, REQUEST)
        } catch (e: Exception) {
            nativeOnResult(requestId, false, "", "", e.message ?: "cannot start picker")
            finish()
        }
    }

    @Suppress("DEPRECATION")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode != REQUEST) {
            return
        }
        val requestId = pendingId
        pendingId = -1
        if (resultCode != RESULT_OK || data == null) {
            nativeOnResult(requestId, false, "", "", null)
            finish()
            return
        }
        val uris = ArrayList<Uri>()
        val clip = data.clipData
        if (clip != null) {
            for (i in 0 until clip.itemCount) {
                clip.getItemAt(i)?.uri?.let { uris.add(it) }
            }
        } else {
            data.data?.let { uris.add(it) }
        }
        val names = ArrayList<String>()
        val read = Intent.FLAG_GRANT_READ_URI_PERMISSION
        val write = Intent.FLAG_GRANT_WRITE_URI_PERMISSION
        for (uri in uris) {
            // Keep the grant across restarts. A tree or an open asks only READ; a save asks
            // READ|WRITE — taking more flags than were granted throws, so fall back to READ.
            try {
                contentResolver.takePersistableUriPermission(uri, read or write)
            } catch (_: SecurityException) {
                try {
                    contentResolver.takePersistableUriPermission(uri, read)
                } catch (_: Exception) {
                }
            } catch (_: Exception) {
            }
            names.add(displayName(uri))
        }
        nativeOnResult(requestId, true, uris.joinToString("\n") { it.toString() }, names.joinToString("\n"), null)
        finish()
    }

    /** The document's display name, else its last path segment. */
    private fun displayName(uri: Uri): String {
        val fromProvider = try {
            contentResolver.query(uri, arrayOf(DocumentsContract.Document.COLUMN_DISPLAY_NAME), null, null, null)?.use { cursor ->
                if (cursor.moveToFirst()) cursor.getString(0) else null
            }
        } catch (_: Exception) {
            null
        }
        return fromProvider ?: uri.lastPathSegment ?: "file"
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        // The answer needs no handling: the permissions are only used by direct file access, and
        // the Storage Access Framework keeps working whatever the answer.
    }

    companion object {
        private const val REQUEST = 0x5AF0
        private const val REQUEST_PERMISSIONS = 0x5AF1
        private const val PREFS = "vectorcraft"
        private const val ASKED = "filePermissionsAsked"
        private const val EXTRA_REQUEST_ID = "requestId"
        private const val EXTRA_KIND = "kind"
        private const val EXTRA_MIME = "mime"
        private const val EXTRA_TITLE = "title"
        private const val EXTRA_INITIAL_URI = "initialUri"
        const val KIND_OPEN = 0
        const val KIND_OPEN_MANY = 1
        const val KIND_SAVE = 2
        const val KIND_TREE = 3
        private var pendingId = -1

        /** Ask for every file permission once, at the first launch: All files access on Android 11+
         *  (the settings screen that grants it), media images on 13+, storage below that. */
        @JvmStatic
        fun requestFilePermissions(activity: Activity) {
            activity.runOnUiThread {
                try {
                    val prefs = activity.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                    if (prefs.getBoolean(ASKED, false)) return@runOnUiThread
                    prefs.edit().putBoolean(ASKED, true).apply()
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                        if (!Environment.isExternalStorageManager()) {
                            try {
                                activity.startActivity(
                                    Intent(
                                        Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                                        Uri.parse("package:" + activity.packageName)
                                    )
                                )
                            } catch (_: Exception) {
                                try {
                                    activity.startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION))
                                } catch (_: Exception) {
                                }
                            }
                        }
                    }
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
                        val needed = ArrayList<String>()
                        if (Build.VERSION.SDK_INT >= 33) {
                            if (activity.checkSelfPermission(Manifest.permission.READ_MEDIA_IMAGES) != PackageManager.PERMISSION_GRANTED) {
                                needed.add(Manifest.permission.READ_MEDIA_IMAGES)
                            }
                        } else {
                            if (activity.checkSelfPermission(Manifest.permission.READ_EXTERNAL_STORAGE) != PackageManager.PERMISSION_GRANTED) {
                                needed.add(Manifest.permission.READ_EXTERNAL_STORAGE)
                            }
                            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q &&
                                activity.checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) != PackageManager.PERMISSION_GRANTED
                            ) {
                                needed.add(Manifest.permission.WRITE_EXTERNAL_STORAGE)
                            }
                        }
                        if (needed.isNotEmpty()) {
                            activity.requestPermissions(needed.toTypedArray(), REQUEST_PERMISSIONS)
                        }
                    }
                } catch (_: Exception) {
                }
            }
        }

        /** Ask the picker on the UI thread; the answer arrives through [nativeOnResult]. */
        @JvmStatic
        fun start(activity: Activity, requestId: Int, kind: Int, mime: String, title: String, initialUri: String) {
            activity.runOnUiThread {
                try {
                    if (activity.isFinishing || activity.isDestroyed) {
                        nativeOnResult(requestId, false, "", "", "activity is finishing")
                        return@runOnUiThread
                    }
                    val launch = Intent(activity, SafBridgeActivity::class.java).apply {
                        putExtra(EXTRA_REQUEST_ID, requestId)
                        putExtra(EXTRA_KIND, kind)
                        putExtra(EXTRA_MIME, mime)
                        putExtra(EXTRA_TITLE, title)
                        putExtra(EXTRA_INITIAL_URI, initialUri)
                        addFlags(Intent.FLAG_ACTIVITY_NO_ANIMATION)
                    }
                    activity.startActivity(launch)
                } catch (e: Exception) {
                    nativeOnResult(requestId, false, "", "", e.message ?: "cannot start picker")
                }
            }
        }
    }

    /** The picker's answer, implemented in Rust (`apps/vectorcraft/src/saf.rs`); URIs and display
     *  names are newline-joined. */
    @JvmStatic
    external fun nativeOnResult(requestId: Int, ok: Boolean, uris: String, names: String, error: String?)
}

