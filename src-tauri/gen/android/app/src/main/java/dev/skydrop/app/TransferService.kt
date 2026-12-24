package dev.skydrop.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager

/** Dit à Android qu'un transfert est en cours, pour qu'il ne nous endorme pas. */
class TransferService : Service() {
  private var cpu: PowerManager.WakeLock? = null
  private var wifi: WifiManager.WifiLock? = null

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    // Toujours s'annoncer d'abord, même s'il n'y a déjà plus rien à faire :
    // Android ferme de force une app qui ne tient pas cette promesse.
    val shown = runCatching {
      if (Build.VERSION.SDK_INT >= 29) startForeground(1, notification(), FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
      else startForeground(1, notification())
    }
    if (!wanted || shown.isFailure) stopSelf() else hold()
    return START_NOT_STICKY
  }

  override fun onCreate() {
    super.onCreate()
    current = this
  }

  override fun onDestroy() {
    super.onDestroy()
    current = null
    cpu?.takeIf { it.isHeld }?.release()
    wifi?.takeIf { it.isHeld }?.release()
  }

  /** Balayée de la liste des apps récentes : c'est qu'on veut tout arrêter. */
  override fun onTaskRemoved(rootIntent: Intent?) = stopSelf()

  @Suppress("DEPRECATION")
  private fun hold() {
    if (cpu != null) return
    // Au cas où la fin nous échapperait : jamais plus de six heures d'affilée.
    cpu = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "SkyDrop:transfer")
      .apply { acquire(6 * 3600_000L) }
    wifi = (applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager)
      ?.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "SkyDrop:transfer")?.apply { acquire() }
  }

  private fun notification(): Notification {
    val channel = NotificationChannel("transfers", getString(R.string.transfers), NotificationManager.IMPORTANCE_LOW)
    getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
    val open = Intent(this, MainActivity::class.java)
    return Notification.Builder(this, "transfers")
      .setSmallIcon(R.drawable.ic_transfer)
      .setContentTitle(getString(R.string.transferring))
      .setContentIntent(PendingIntent.getActivity(this, 0, open, PendingIntent.FLAG_IMMUTABLE))
      .setOngoing(true)
      .build()
  }

  /** Tout se passe sur le fil principal : ces deux valeurs ne se croisent jamais. */
  companion object {
    private var current: TransferService? = null
    private var wanted = false

    fun run(context: Context, on: Boolean) {
      if (on == wanted) return
      wanted = on
      // Refusé si l'app n'est plus à l'écran : le transfert continue sans garantie.
      if (on) runCatching { context.startForegroundService(Intent(context, TransferService::class.java)) }
      else current?.stopSelf()
    }
  }
}
