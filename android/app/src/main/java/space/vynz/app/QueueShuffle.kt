package space.vynz.app

import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.source.ShuffleOrder
import kotlin.random.Random

/**
 * Masaüstündeki karıştırma davranışı: açılınca çalan parça başta kalır, gerisi karışır.
 * ExoPlayer'ın varsayılan düzeni eklenen parçaları rastgele yere koyar; burada
 * - sona eklenenler (sıraya ekle, radyo) karışık sıranın da sonuna,
 * - araya eklenenler (sıradaki çal) önceki parçanın karışık sıradaki yerinin hemen ardına girer.
 */
@UnstableApi
class QueueShuffle private constructor(private val order: IntArray) : ShuffleOrder {
    /** pos[i]: i. öğenin karışık sıradaki yeri. */
    private val pos = IntArray(order.size).also { p -> order.forEachIndexed { at, i -> p[i] = at } }

    override fun getLength() = order.size

    override fun getNextIndex(index: Int): Int = pos[index].let { if (it + 1 < order.size) order[it + 1] else C.INDEX_UNSET }

    override fun getPreviousIndex(index: Int): Int = pos[index].let { if (it > 0) order[it - 1] else C.INDEX_UNSET }

    override fun getFirstIndex() = if (order.isEmpty()) C.INDEX_UNSET else order[0]

    override fun getLastIndex() = if (order.isEmpty()) C.INDEX_UNSET else order[order.size - 1]

    override fun cloneAndInsert(insertionIndex: Int, insertionCount: Int): ShuffleOrder {
        // Boş sıraya toplu ekleme = yeni liste: tümüyle karıştır (başlangıç parçası hizmette ayarlanır).
        if (order.isEmpty()) return shuffled(insertionCount, C.INDEX_UNSET)
        val shifted = order.map { if (it >= insertionIndex) it + insertionCount else it }
        val at = when {
            insertionIndex >= order.size -> shifted.size
            insertionIndex == 0 -> 0
            else -> pos[insertionIndex - 1] + 1
        }
        val added = (insertionIndex until insertionIndex + insertionCount).toList()
        return QueueShuffle((shifted.subList(0, at) + added + shifted.subList(at, shifted.size)).toIntArray())
    }

    override fun cloneAndRemove(indexFrom: Int, indexToExclusive: Int): ShuffleOrder {
        val n = indexToExclusive - indexFrom
        return QueueShuffle(
            order.filter { it < indexFrom || it >= indexToExclusive }.map { if (it >= indexToExclusive) it - n else it }.toIntArray(),
        )
    }

    override fun cloneAndClear(): ShuffleOrder = QueueShuffle(IntArray(0))

    companion object {
        /** Kaydedilmiş sıradan; geçerli bir permütasyon değilse `null`. */
        fun of(order: IntArray, n: Int): QueueShuffle? =
            if (order.size == n && order.sorted() == (0 until n).toList()) QueueShuffle(order) else null

        /** `n` öğelik karışık sıra; `first` geçerliyse başta durur. */
        fun shuffled(n: Int, first: Int): QueueShuffle {
            val rest = (0 until n).filter { it != first }.shuffled(Random)
            return QueueShuffle((if (first in 0 until n) listOf(first) + rest else rest).toIntArray())
        }
    }
}
