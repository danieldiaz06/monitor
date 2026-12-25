package com.misapps.monitor

import android.app.ActivityManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.hardware.display.DisplayManager
import android.net.TrafficStats
import android.os.BatteryManager
import android.os.Build
import android.os.PowerManager
import android.os.SystemClock
import android.view.Display
import java.io.File
import kotlin.math.abs

enum class Grupo(val etiqueta: String, val nombre: String, val color: Int) {
    PANTALLA("PAN", "Pantalla", 0xFFFFC857.toInt()),
    CPU("CPU", "Procesador", 0xFF6CB6FF.toInt()),
    RAM("RAM", "Memoria", 0xFFC79BFF.toInt()),
    BATERIA("BAT", "Batería", 0xFF7BD88F.toInt()),
    RED("RED", "Red", 0xFFFF9E80.toInt()),
}

enum class Metrica(val grupo: Grupo, val nombre: String, val deSerie: Boolean) {
    HERCIOS(Grupo.PANTALLA, "Frecuencia de la pantalla", false),
    CPU_MHZ(Grupo.CPU, "Frecuencia", true),
    CPU_CALOR(Grupo.CPU, "Estado térmico", true),
    RAM_PCT(Grupo.RAM, "Uso", true),
    RAM_GB(Grupo.RAM, "Memoria ocupada", false),
    BAT_TEMP(Grupo.BATERIA, "Temperatura", true),
    BAT_PCT(Grupo.BATERIA, "Carga", false),
    BAT_VATIOS(Grupo.BATERIA, "Consumo", true),
    RED_BAJADA(Grupo.RED, "Bajada", false),
    RED_SUBIDA(Grupo.RED, "Subida", false),
}

/** Un dato escrito y si hay que destacarlo: 1 en amarillo, 2 en rojo. */
class Lectura(val texto: String, val alerta: Int = 0)

class Lector(private val c: Context) {
    private val memoria = c.getSystemService(ActivityManager::class.java)
    private val energia = c.getSystemService(PowerManager::class.java)
    private val bateria = c.getSystemService(BatteryManager::class.java)
    private val pantalla = c.getSystemService(DisplayManager::class.java).getDisplay(Display.DEFAULT_DISPLAY)
    private val nucleos = (File("/sys/devices/system/cpu").listFiles() ?: emptyArray())
        .filter { Regex("cpu[0-9]+").matches(it.name) }
        .map { File(it, "cpufreq/scaling_cur_freq") }
    private var antes = 0L
    private var bajados = 0L
    private var subidos = 0L

    /** Lo que el móvil no deja leer no sale en el mapa. */
    fun leer(): Map<Metrica, Lectura> {
        val r = HashMap<Metrica, Lectura>()
        pantalla?.let { r[Metrica.HERCIOS] = Lectura("%.0f Hz".format(it.refreshRate)) }

        // La del núcleo más rápido. Algunos fabricantes no dejan leerla.
        nucleos.mapNotNull { f -> runCatching { f.readText().trim().toLong() }.getOrNull() }.maxOrNull()?.takeIf { it > 0 }
            ?.let { r[Metrica.CPU_MHZ] = Lectura("${it / 1000} MHz") }
        if (Build.VERSION.SDK_INT >= 29) {
            val n = energia.currentThermalStatus
            r[Metrica.CPU_CALOR] = when (n) {
                0 -> Lectura("normal")
                1 -> Lectura("templado")
                2 -> Lectura("caliente", 1)
                else -> Lectura("frenado", 2)
            }
        }

        val m = ActivityManager.MemoryInfo().also(memoria::getMemoryInfo)
        val ocupada = m.totalMem - m.availMem
        r[Metrica.RAM_PCT] = Lectura("${ocupada * 100 / m.totalMem} %", if (m.lowMemory) 2 else 0)
        r[Metrica.RAM_GB] = Lectura("%.1f GB".format(ocupada / 1073741824.0))

        c.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))?.let { b ->
            val grados = b.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, 0) / 10.0
            if (grados > 0) r[Metrica.BAT_TEMP] = Lectura("%.0f °C".format(grados), if (grados >= 45) 2 else if (grados >= 40) 1 else 0)
            val total = b.getIntExtra(BatteryManager.EXTRA_SCALE, 0)
            if (total > 0) r[Metrica.BAT_PCT] = Lectura("${b.getIntExtra(BatteryManager.EXTRA_LEVEL, 0) * 100 / total} %")
            val voltios = b.getIntExtra(BatteryManager.EXTRA_VOLTAGE, 0) / 1000.0
            vatios(bateria.getLongProperty(BatteryManager.BATTERY_PROPERTY_CURRENT_NOW), voltios)?.let {
                r[Metrica.BAT_VATIOS] = Lectura("%.1f W".format(it))
            }
        }

        val ahora = SystemClock.elapsedRealtime()
        val b = TrafficStats.getTotalRxBytes()
        val s = TrafficStats.getTotalTxBytes()
        if (antes > 0 && ahora > antes && b >= 0) {
            r[Metrica.RED_BAJADA] = Lectura("↓" + velocidad((b - bajados) * 1000 / (ahora - antes)))
            r[Metrica.RED_SUBIDA] = Lectura("↑" + velocidad((s - subidos) * 1000 / (ahora - antes)))
        }
        antes = ahora
        bajados = b
        subidos = s
        return r
    }

    companion object {
        /** La corriente debería venir en microamperios, pero hay móviles que la dan en miliamperios. */
        fun vatios(corriente: Long, voltios: Double): Double? {
            if (corriente == 0L || corriente == Long.MIN_VALUE || voltios <= 0) return null
            val i = abs(corriente)
            return (if (i < 10_000) i / 1e3 else i / 1e6) * voltios
        }

        fun velocidad(bytes: Long): String = when {
            bytes < 0 -> "0 KB/s"
            bytes < 1024 * 1024 -> "${bytes / 1024} KB/s"
            else -> "%.1f MB/s".format(bytes / 1048576.0)
        }
    }
}

class Ajustes(c: Context) {
    private val p = c.getSharedPreferences("panel", Context.MODE_PRIVATE)

    fun elegida(m: Metrica) = p.getBoolean(m.name, m.deSerie)
    fun elegir(m: Metrica, si: Boolean) = p.edit().putBoolean(m.name, si).apply()

    /** 0 arriba a la izquierda, 1 arriba a la derecha, 2 abajo a la izquierda, 3 abajo a la derecha. */
    var esquina: Int
        get() = p.getInt("esquina", 0)
        set(v) = p.edit().putInt("esquina", v).apply()
    var tamano: Int
        get() = p.getInt("tamano", 13)
        set(v) = p.edit().putInt("tamano", v).apply()
    var fondo: Int
        get() = p.getInt("fondo", 55)
        set(v) = p.edit().putInt("fondo", v).apply()
}
