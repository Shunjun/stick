package io.stickclip.app

import android.app.AlertDialog
import android.content.Context
import android.content.Intent
import android.net.wifi.WifiManager
import android.os.Bundle
import android.util.AtomicFile
import java.io.File
import java.io.IOException
import android.widget.Toast

class MainActivity : TauriActivity() {
    private external fun foreground(active: Boolean)
    private external fun submitShared(text: String): Boolean
    private var multicast: WifiManager.MulticastLock? = null
    private val inbox by lazy { AtomicFile(File(noBackupFilesDir, "pending-share")) }
    private var pending: String? = null
    private var prompt: AlertDialog? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (inbox.baseFile.length() in 1L..262144L) {
            try { pending = inbox.readFully().toString(Charsets.UTF_8) }
            catch (_: IOException) { Toast.makeText(this, "Cannot load shared text", Toast.LENGTH_LONG).show() }
        }
        accept(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        accept(intent)
        if (hasWindowFocus()) showShare()
    }

    private fun accept(intent: Intent) {
        if (intent.action != Intent.ACTION_SEND || intent.type != "text/plain") return
        val text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()
        intent.removeExtra(Intent.EXTRA_TEXT)
        intent.action = Intent.ACTION_MAIN
        if (text.isNullOrEmpty() || text.length > 262144 || text.toByteArray().size > 262144) {
            Toast.makeText(this, "Share 1–262144 bytes of text", Toast.LENGTH_LONG).show()
            return
        }
        if (text.trimStart().startsWith("stick-invite:v1:")) {
            Toast.makeText(this, "Use an invitation in the pairing screen", Toast.LENGTH_LONG).show()
            return
        }
        try {
            val out = inbox.startWrite()
            try {
                out.write(text.toByteArray())
                inbox.finishWrite(out)
            } catch (e: IOException) {
                inbox.failWrite(out)
                throw e
            }
        } catch (_: IOException) {
            Toast.makeText(this, "Cannot save shared text", Toast.LENGTH_LONG).show()
            return
        }
        prompt?.dismiss()
        prompt = null
        pending = text
    }

    private fun clearShare() {
        pending = null
        inbox.delete()
    }

    private fun showShare() {
        val text = pending ?: return
        if (prompt != null || isFinishing) return
        val alert = AlertDialog.Builder(this)
            .setTitle("Send shared text to online devices?")
            .setMessage(text.take(240))
            .setPositiveButton("Send") { _, _ ->
                if (submitShared(text)) clearShare()
                else Toast.makeText(this, "Reopen Stick when the LAN session is ready", Toast.LENGTH_LONG).show()
            }
            .setNegativeButton("Cancel") { _, _ -> clearShare() }
            .setOnCancelListener { clearShare() }
            .create()
        prompt = alert
        alert.setOnDismissListener { if (prompt === alert) prompt = null }
        alert.show()
    }

    override fun onResume() {
        super.onResume()
        val wifi = applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
        try {
            multicast = wifi?.createMulticastLock("Stick discovery")?.apply { acquire() }
        } catch (_: SecurityException) {
            Toast.makeText(this, "Wi-Fi multicast permission denied", Toast.LENGTH_LONG).show()
        }
        foreground(true)
        window.decorView.post { showShare() }
    }
    override fun onPause() {
        foreground(false)
        multicast?.let { if (it.isHeld) it.release() }
        multicast = null
        super.onPause()
    }
}
