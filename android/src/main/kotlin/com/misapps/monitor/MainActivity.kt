package com.misapps.monitor

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.CheckBox
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.TextView

class MainActivity : Activity() {
    private val tenue = Color.rgb(0xB0, 0xB4, 0xBA)
    private val reloj = Handler(Looper.getMainLooper())
    private lateinit var ajustes: Ajustes
    private lateinit var lector: Lector
    private lateinit var boton: TextView
    private val valores = HashMap<Metrica, TextView>()

    private val refrescar = object : Runnable {
        override fun run() {
            val l = lector.leer()
            for ((m, t) in valores) t.text = l[m]?.texto ?: "--"
            boton.text = if (Panel.abierto) "Quitar el panel" else "Mostrar el panel"
            reloj.postDelayed(this, 1000)
        }
    }

    private fun dp(n: Int) = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, n.toFloat(), resources.displayMetrics).toInt()

    private fun texto(t: String, tamano: Float = 16f, color: Int = Color.WHITE) = TextView(this).apply {
        text = t
        textSize = tamano
        setTextColor(color)
    }

    private fun titulo(t: String, color: Int = tenue) = texto(t, 14f, color).apply {
        typeface = Typeface.DEFAULT_BOLD
        setPadding(0, dp(20), 0, dp(4))
    }

    /** Se guarda y, si el panel está puesto, se aplica al momento. */
    private fun aplicar() {
        if (Panel.abierto) startForegroundService(Intent(this, Panel::class.java))
    }

    private fun deslizador(nombre: String, desde: Int, hasta: Int, valor: Int, unidad: String, cambio: (Int) -> Unit): View {
        val rotulo = texto("$nombre: $valor$unidad")
        val barra = SeekBar(this).apply {
            max = hasta - desde
            progress = valor - desde
            contentDescription = nombre
            setPadding(dp(12), dp(12), dp(12), dp(12))
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(s: SeekBar, p: Int, usuario: Boolean) {
                    if (!usuario) return
                    rotulo.text = "$nombre: ${p + desde}$unidad"
                    cambio(p + desde)
                    aplicar()
                }
                override fun onStartTrackingTouch(s: SeekBar) = Unit
                override fun onStopTrackingTouch(s: SeekBar) = Unit
            })
        }
        return LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, dp(8), 0, 0)
            addView(rotulo)
            addView(barra, MATCH_PARENT, WRAP_CONTENT)
        }
    }

    override fun onCreate(estado: Bundle?) {
        super.onCreate(estado)
        ajustes = Ajustes(this)
        lector = Lector(this)
        boton = texto("", 17f).apply {
            gravity = Gravity.CENTER
            typeface = Typeface.DEFAULT_BOLD
            setTextColor(Color.rgb(0x12, 0x13, 0x15))
            background = GradientDrawable().apply { cornerRadius = dp(24).toFloat(); setColor(Color.WHITE) }
            setPadding(dp(24), dp(13), dp(24), dp(13))
            isClickable = true
            isFocusable = true
            setOnClickListener { alternar() }
        }
        val columna = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(24), dp(24), dp(24), dp(32))
            addView(texto("Monitor", 30f).apply { typeface = Typeface.DEFAULT_BOLD })
            addView(texto("Elige qué datos se ven sobre las demás apps.", 16f, tenue).apply { setPadding(0, dp(4), 0, dp(20)) })
            addView(boton, MATCH_PARENT, WRAP_CONTENT)
        }
        for (g in Grupo.entries) {
            columna.addView(titulo(g.nombre, g.color))
            for (m in Metrica.entries.filter { it.grupo == g }) {
                val valor = texto("--").apply { typeface = Typeface.MONOSPACE }
                valores[m] = valor
                columna.addView(LinearLayout(this).apply {
                    gravity = Gravity.CENTER_VERTICAL
                    minimumHeight = dp(48)
                    addView(CheckBox(context).apply {
                        text = m.nombre
                        textSize = 16f
                        setTextColor(Color.WHITE)
                        isChecked = ajustes.elegida(m)
                        setOnCheckedChangeListener { _, si -> ajustes.elegir(m, si); aplicar() }
                    }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
                    addView(valor)
                })
            }
        }
        columna.addView(titulo("Panel"))
        val esquinas = arrayOf("↖ Arriba a la izquierda", "↗ Arriba a la derecha", "↙ Abajo a la izquierda", "↘ Abajo a la derecha")
        columna.addView(texto("Esquina: " + esquinas[ajustes.esquina]).apply {
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = dp(48)
            setOnClickListener {
                ajustes.esquina = (ajustes.esquina + 1) % 4
                text = "Esquina: " + esquinas[ajustes.esquina]
                aplicar()
            }
        }, MATCH_PARENT, WRAP_CONTENT)
        columna.addView(deslizador("Tamaño", 9, 24, ajustes.tamano, "") { ajustes.tamano = it })
        columna.addView(deslizador("Fondo", 0, 100, ajustes.fondo, " %") { ajustes.fondo = it })
        columna.addView(texto(
            "Android no deja que una app mida los FPS, la gráfica o el uso del procesador de las demás. Donde pone «--», este móvil no da el dato.",
            14f, tenue,
        ).apply { setPadding(0, dp(20), 0, 0) })
        setContentView(ScrollView(this).apply {
            setBackgroundColor(Color.rgb(0x16, 0x17, 0x1A))
            fitsSystemWindows = true
            addView(columna)
        })
    }

    private fun alternar() {
        if (Panel.abierto) {
            stopService(Intent(this, Panel::class.java))
        } else if (!Settings.canDrawOverlays(this)) {
            startActivity(Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:$packageName")))
            return
        } else {
            if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
            }
            startForegroundService(Intent(this, Panel::class.java))
        }
        reloj.postDelayed({ boton.text = if (Panel.abierto) "Quitar el panel" else "Mostrar el panel" }, 200)
    }

    override fun onResume() {
        super.onResume()
        refrescar.run()
        Actualizador.alAbrir(this, "danieldiaz06/monitor")
    }

    override fun onPause() {
        super.onPause()
        reloj.removeCallbacks(refrescar)
    }

    override fun onStop() {
        super.onStop()
        Actualizador.alSalir(this)
    }
}
