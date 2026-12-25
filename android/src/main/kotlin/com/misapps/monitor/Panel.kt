package com.misapps.monitor

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.PixelFormat
import android.graphics.Typeface
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import android.view.WindowManager.LayoutParams

/** Mantiene el panel sobre las demás apps. No recibe toques: pasan a lo que hay debajo. */
class Panel : Service() {
    private val reloj = Handler(Looper.getMainLooper())
    private lateinit var ventanas: WindowManager
    private lateinit var ajustes: Ajustes
    private lateinit var lector: Lector
    private var vista: Datos? = null

    private val leer = object : Runnable {
        override fun run() {
            actualizar()
            reloj.postDelayed(this, 1000)
        }
    }

    /** Con la pantalla apagada no se lee nada. */
    private val pantalla = object : BroadcastReceiver() {
        override fun onReceive(c: Context, i: Intent) {
            reloj.removeCallbacks(leer)
            if (i.action == Intent.ACTION_SCREEN_ON) leer.run()
        }
    }

    override fun onBind(i: Intent?) = null

    override fun onCreate() {
        super.onCreate()
        ventanas = getSystemService(WindowManager::class.java)
        ajustes = Ajustes(this)
        lector = Lector(this)
        registerReceiver(pantalla, IntentFilter(Intent.ACTION_SCREEN_ON).apply { addAction(Intent.ACTION_SCREEN_OFF) })
    }

    override fun onStartCommand(i: Intent?, marcas: Int, id: Int): Int {
        if (i?.action == PARAR || !Settings.canDrawOverlays(this)) {
            // Aunque se vaya a parar, Android exige haberse mostrado como servicio en primer plano.
            mostrarAviso()
            stopSelf()
            return START_NOT_STICKY
        }
        mostrarAviso()
        reloj.removeCallbacks(leer)
        leer.run()
        abierto = true
        return START_STICKY
    }

    private fun mostrarAviso() {
        getSystemService(NotificationManager::class.java)
            .createNotificationChannel(NotificationChannel("panel", "Panel", NotificationManager.IMPORTANCE_LOW))
        val fijo = PendingIntent.FLAG_IMMUTABLE
        val aviso = Notification.Builder(this, "panel")
            .setSmallIcon(R.drawable.ic_aviso)
            .setContentTitle("El panel está en pantalla")
            .setContentIntent(PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), fijo))
            .addAction(Notification.Action.Builder(null, "Quitar", PendingIntent.getService(this, 1, Intent(this, Panel::class.java).setAction(PARAR), fijo)).build())
            .setOngoing(true)
            .build()
        if (Build.VERSION.SDK_INT >= 34) startForeground(1, aviso, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE) else startForeground(1, aviso)
    }

    @SuppressLint("RtlHardcoded")
    private fun actualizar() {
        val v = vista ?: Datos(this)
        v.poner(lector.leer(), ajustes)
        val margen = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, 8f, resources.displayMetrics).toInt()
        val p = LayoutParams(
            v.ancho, v.alto, LayoutParams.TYPE_APPLICATION_OVERLAY,
            LayoutParams.FLAG_NOT_FOCUSABLE or LayoutParams.FLAG_NOT_TOUCHABLE or LayoutParams.FLAG_LAYOUT_NO_LIMITS,
            PixelFormat.TRANSLUCENT,
        ).apply {
            val e = ajustes.esquina
            gravity = (if (e < 2) Gravity.TOP else Gravity.BOTTOM) or (if (e % 2 == 0) Gravity.LEFT else Gravity.RIGHT)
            x = margen
            y = margen
            // Desde Android 12 una ventana que deja pasar los toques no puede ser del todo opaca.
            alpha = 0.8f
        }
        if (vista == null) ventanas.addView(v, p) else ventanas.updateViewLayout(v, p)
        vista = v
        v.invalidate()
    }

    override fun onDestroy() {
        abierto = false
        reloj.removeCallbacks(leer)
        unregisterReceiver(pantalla)
        vista?.let(ventanas::removeView)
        super.onDestroy()
    }

    companion object {
        const val PARAR = "com.misapps.monitor.PARAR"
        @Volatile var abierto = false
            private set
    }
}

/** Una fila por componente, con los datos alineados a la derecha, como en Windows. */
class Datos(c: Context) : View(c) {
    private class Trozo(val fila: Int, val columna: Int, val texto: String, val color: Int)

    private val letra = Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = Typeface.create(Typeface.MONOSPACE, Typeface.BOLD) }
    private val placa = Paint(Paint.ANTI_ALIAS_FLAG)
    private var trozos = emptyList<Trozo>()
    private var paso = 0f
    private var fila = 0f
    private var margen = 0f
    var ancho = 1
        private set
    var alto = 1
        private set

    fun poner(datos: Map<Metrica, Lectura>, a: Ajustes) {
        letra.textSize = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, a.tamano.toFloat(), resources.displayMetrics)
        paso = letra.measureText("0")
        fila = letra.fontSpacing * 1.05f
        margen = letra.textSize * 0.55f
        placa.color = Color.argb(a.fondo * 255 / 100, 0x10, 0x12, 0x14)
        val t = ArrayList<Trozo>()
        var n = 0
        for (g in Grupo.entries) {
            val suyas = Metrica.entries.filter { it.grupo == g && a.elegida(it) }
            if (suyas.isEmpty()) continue
            t += Trozo(n, 0, g.etiqueta, g.color)
            var fin = 4
            for (m in suyas) {
                fin += 10
                val d = datos[m]
                val texto = d?.texto ?: "--"
                val color = when {
                    d == null -> 0xFF9AA0A6.toInt()
                    d.alerta == 2 -> 0xFFFF6B6B.toInt()
                    d.alerta == 1 -> 0xFFFFC857.toInt()
                    else -> Color.WHITE
                }
                t += Trozo(n, fin - texto.length, texto, color)
            }
            n++
        }
        trozos = t
        ancho = ((t.maxOfOrNull { it.columna + it.texto.length } ?: 0) * paso + margen * 2).toInt().coerceAtLeast(1)
        alto = (n * fila + margen * 1.4f).toInt().coerceAtLeast(1)
    }

    override fun onMeasure(w: Int, h: Int) = setMeasuredDimension(ancho, alto)

    override fun onDraw(l: Canvas) {
        if (trozos.isEmpty()) return
        val radio = letra.textSize * 0.4f
        l.drawRoundRect(0f, 0f, width.toFloat(), height.toFloat(), radio, radio, placa)
        for (t in trozos) {
            val x = margen + t.columna * paso
            val y = margen * 0.7f + t.fila * fila - letra.ascent()
            letra.color = Color.argb(200, 0, 0, 0)
            l.drawText(t.texto, x + 2, y + 2, letra)
            letra.color = t.color
            l.drawText(t.texto, x, y, letra)
        }
    }
}
