package com.voiscrption.app

import android.content.Context
import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import android.net.Uri
import java.io.File
import java.io.RandomAccessFile
import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Turns the sound of an audio or video file (MP3, M4A, AAC, MP4, OGG, Opus, FLAC, 3GP, WebM…) into a 16-bit WAV,
 * with the phone's own decoders, so Android needs no FFmpeg. The WAV keeps the file's sample rate and channels;
 * the app then makes it 16 kHz mono as it does for any WAV.
 */
object Decoder {
  /** 0 done, 1 no sound track, 2 cannot read, 3 stopped. */
  @JvmStatic
  fun toWav(ctx: Context, source: String, target: String): Int {
    val extractor = MediaExtractor()
    try {
      if (source.startsWith("content://")) extractor.setDataSource(ctx, Uri.parse(source), null)
      else extractor.setDataSource(source)
    } catch (e: Exception) {
      extractor.release()
      return 2
    }
    var track = -1
    var format: MediaFormat? = null
    for (i in 0 until extractor.trackCount) {
      val f = extractor.getTrackFormat(i)
      if (f.getString(MediaFormat.KEY_MIME)?.startsWith("audio/") == true) { track = i; format = f; break }
    }
    if (track < 0 || format == null) { extractor.release(); return 1 }
    extractor.selectTrack(track)
    val mime = format.getString(MediaFormat.KEY_MIME)!!
    val codec = try {
      MediaCodec.createDecoderByType(mime).apply { configure(format, null, null, 0); start() }
    } catch (e: Exception) {
      extractor.release()
      return 2
    }
    var rate = format.getInteger(MediaFormat.KEY_SAMPLE_RATE)
    var channels = format.getInteger(MediaFormat.KEY_CHANNEL_COUNT)
    val out = RandomAccessFile(File(target), "rw")
    out.setLength(0)
    out.write(ByteArray(44)) // the header is written at the end, when the length is known
    var bytes = 0L
    val info = MediaCodec.BufferInfo()
    var inputDone = false
    var outputDone = false
    var chunk = ByteArray(0)
    try {
      while (!outputDone) {
        if (!inputDone) {
          val i = codec.dequeueInputBuffer(10_000)
          if (i >= 0) {
            val buf = codec.getInputBuffer(i)!!
            val n = extractor.readSampleData(buf, 0)
            if (n < 0) {
              codec.queueInputBuffer(i, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
              inputDone = true
            } else {
              codec.queueInputBuffer(i, 0, n, extractor.sampleTime, 0)
              extractor.advance()
            }
          }
        }
        val o = codec.dequeueOutputBuffer(info, 10_000)
        when {
          o == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
            val f = codec.outputFormat
            rate = f.getInteger(MediaFormat.KEY_SAMPLE_RATE)
            channels = f.getInteger(MediaFormat.KEY_CHANNEL_COUNT)
          }
          o >= 0 -> {
            if (info.size > 0) {
              val buf = codec.getOutputBuffer(o)!!
              buf.position(info.offset)
              buf.limit(info.offset + info.size)
              if (chunk.size < info.size) chunk = ByteArray(info.size)
              buf.get(chunk, 0, info.size)
              out.write(chunk, 0, info.size)
              bytes += info.size
            }
            codec.releaseOutputBuffer(o, false)
            if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) outputDone = true
          }
        }
      }
      out.seek(0)
      out.write(header(bytes, rate, channels))
      return if (bytes > 0) 0 else 1
    } catch (e: Exception) {
      return 2
    } finally {
      runCatching { codec.stop() }
      runCatching { codec.release() }
      extractor.release()
      out.close()
    }
  }

  private fun header(data: Long, rate: Int, channels: Int): ByteArray {
    val b = ByteBuffer.allocate(44).order(ByteOrder.LITTLE_ENDIAN)
    val size = data.coerceAtMost(0xFFFF_FFF0L - 36).toInt()
    b.put("RIFF".toByteArray()); b.putInt(36 + size); b.put("WAVE".toByteArray())
    b.put("fmt ".toByteArray()); b.putInt(16); b.putShort(1); b.putShort(channels.toShort())
    b.putInt(rate); b.putInt(rate * channels * 2); b.putShort((channels * 2).toShort()); b.putShort(16)
    b.put("data".toByteArray()); b.putInt(size)
    return b.array()
  }
}
