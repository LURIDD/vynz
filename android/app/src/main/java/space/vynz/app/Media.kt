package space.vynz.app

import android.net.Uri
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import space.vynz.ffi.Track

fun Track.toMediaItem(): MediaItem =
    MediaItem.Builder()
        .setMediaId(id)
        .setUri(PlaybackService.uriOf(id))
        .setMediaMetadata(
            MediaMetadata.Builder()
                .setTitle(title)
                .setArtist(artist)
                .setAlbumTitle(album.ifEmpty { null })
                .setArtworkUri(thumb.takeIf { it.isNotEmpty() }?.let(Uri::parse))
                .setDurationMs(if (duration > 0) (duration * 1000).toLong() else null)
                .build(),
        )
        .build()

fun MediaItem.toTrack(): Track {
    val m = mediaMetadata
    return Track(
        id = mediaId,
        title = m.title?.toString() ?: "",
        artist = m.artist?.toString() ?: "",
        album = m.albumTitle?.toString() ?: "",
        duration = (m.durationMs ?: 0L) / 1000f,
        thumb = m.artworkUri?.toString() ?: "",
    )
}
