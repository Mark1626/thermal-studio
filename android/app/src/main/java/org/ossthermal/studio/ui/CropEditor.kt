package org.ossthermal.studio.ui

import android.graphics.Bitmap
import android.graphics.Matrix
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import uniffi.thermal_ffi.ImageCrop
import uniffi.thermal_ffi.ImageRotation

// The box is kept in "view" coordinates (0–1 across the photo as shown, after rotation) and stored as
// an ImageCrop in photo pixels (before rotation), so rotating keeps the same part. Same as the desktop.

/** How close to an edge or corner a touch grabs it. */
private val GRAB = 24.dp

/** Smallest box on screen. */
private val MIN_SIZE = 32.dp

private val SHADE = Color.Black.copy(alpha = 0.6f)

private val WHOLE = Rect(0f, 0f, 1f, 1f)

/** What a drag does to the box. */
private sealed interface Grab {
    data object Move : Grab

    /** Move these edges (two of them at a corner). */
    data class Resize(val left: Boolean, val right: Boolean, val top: Boolean, val bottom: Boolean) : Grab

    /** Draw a new box from this point (view coordinates). */
    data class New(val anchor: Offset) : Grab
}

/**
 * The photo, turned the way it will print, with a box to drag: its edges or corners resize it, inside
 * moves it, and outside draws a new one. [onCrop] hears about every change while dragging.
 *
 * [photo] is an upright copy of a photo that is [photoSize] pixels, the units of [crop].
 */
@Composable
fun CropEditor(
    photo: ImageBitmap,
    photoSize: IntSize,
    rotation: ImageRotation,
    crop: ImageCrop?,
    onCrop: (ImageCrop?) -> Unit,
    modifier: Modifier = Modifier,
) {
    val turned = remember(photo, rotation) { photo.turned(rotation) }
    val saved = cropToView(crop, rotation, photoSize)
    val latestSaved by rememberUpdatedState(saved)
    val latestOnCrop by rememberUpdatedState(onCrop)
    // The box while a finger is down; shown instead of the saved one, which is rounded to whole pixels.
    var dragging by remember { mutableStateOf<Rect?>(null) }

    BoxWithConstraints(modifier, contentAlignment = Alignment.Center) {
        val aspect = turned.width.toFloat() / turned.height.coerceAtLeast(1)
        val fitWidth = min(maxWidth.value, maxHeight.value * aspect)
        Box(Modifier.size(fitWidth.dp, (fitWidth / aspect).dp)) {
            Image(
                bitmap = turned,
                contentDescription = "Photo to crop",
                contentScale = ContentScale.FillBounds,
                modifier = Modifier.fillMaxSize(),
            )
            Canvas(
                Modifier
                    .fillMaxSize()
                    .pointerInput(rotation, photoSize) {
                        val reach = GRAB.toPx()
                        awaitEachGesture {
                            val down = awaitFirstDown()
                            val box = Size(size.width.toFloat(), size.height.toFloat())
                            val minBox = Offset(MIN_SIZE.toPx() / box.width, MIN_SIZE.toPx() / box.height)
                            val start = latestSaved
                            val grab = grabAt(start.scaled(box), down.position, reach)
                                ?: Grab.New(down.position.unscaled(box).inPhoto())
                            down.consume()
                            drag(down.id) { change ->
                                change.consume()
                                val moved = change.position - down.position
                                val r = afterDrag(grab, start, moved.unscaled(box), minBox)
                                // A new box only counts once it's big enough, so a tap doesn't crop.
                                if (grab is Grab.New && (r.width < minBox.x || r.height < minBox.y)) return@drag
                                dragging = r
                                latestOnCrop(viewToCrop(r, rotation, photoSize))
                            }
                            dragging = null
                        }
                    },
            ) {
                drawCropBox((dragging ?: saved).scaled(size), guides = dragging != null)
            }
        }
    }
}

private fun DrawScope.drawCropBox(b: Rect, guides: Boolean) {
    // Shade the four strips around the box.
    drawRect(SHADE, Offset.Zero, Size(size.width, b.top))
    drawRect(SHADE, Offset(0f, b.bottom), Size(size.width, size.height - b.bottom))
    drawRect(SHADE, Offset(0f, b.top), Size(b.left, b.height))
    drawRect(SHADE, Offset(b.right, b.top), Size(size.width - b.right, b.height))
    // Rule-of-thirds guides while dragging.
    if (guides) {
        val guide = Color.White.copy(alpha = 0.45f)
        for (t in listOf(1f / 3, 2f / 3)) {
            val x = b.left + b.width * t
            val y = b.top + b.height * t
            drawLine(guide, Offset(x, b.top), Offset(x, b.bottom), 1.dp.toPx())
            drawLine(guide, Offset(b.left, y), Offset(b.right, y), 1.dp.toPx())
        }
    }
    // A dark outline under a white one, so the box shows on light and dark photos.
    drawRect(Color.Black.copy(alpha = 0.45f), b.topLeft, b.size, style = Stroke(3.dp.toPx()))
    drawRect(Color.White, b.topLeft, b.size, style = Stroke(1.5.dp.toPx()))
    val handle = 5.dp.toPx()
    for (x in listOf(b.left, b.center.x, b.right)) {
        for (y in listOf(b.top, b.center.y, b.bottom)) {
            if (x == b.center.x && y == b.center.y) continue
            drawCircle(Color.White, handle, Offset(x, y))
            drawCircle(Color.Black.copy(alpha = 0.6f), handle, Offset(x, y), style = Stroke(1.dp.toPx()))
        }
    }
}

/** Which handle of [box] (on screen) is at [p], if any: an edge or corner, else the inside. */
private fun grabAt(box: Rect, p: Offset, reach: Float): Grab? {
    if (!box.inflate(reach).contains(p)) return null
    // Edges reach in at most a quarter of the way, so even a small box can be moved.
    val innerX = min(reach, box.width / 4)
    val innerY = min(reach, box.height / 4)
    val left = p.x <= box.left + innerX
    val right = !left && p.x >= box.right - innerX
    val top = p.y <= box.top + innerY
    val bottom = !top && p.y >= box.bottom - innerY
    return when {
        left || right || top || bottom -> Grab.Resize(left, right, top, bottom)
        box.contains(p) -> Grab.Move
        else -> null
    }
}

/** The box after dragging by [delta] (view coordinates), kept inside the photo and at least [min]. */
private fun afterDrag(grab: Grab, start: Rect, delta: Offset, min: Offset): Rect = when (grab) {
    Grab.Move -> {
        val dx = delta.x.coerceAtLeast(-start.left).coerceAtMost(1f - start.right)
        val dy = delta.y.coerceAtLeast(-start.top).coerceAtMost(1f - start.bottom)
        start.translate(dx, dy)
    }
    // coerceAtMost then coerceAtLeast rather than coerceIn, which throws if a saved box is already tiny.
    is Grab.Resize -> Rect(
        left = if (grab.left) (start.left + delta.x).coerceAtMost(start.right - min.x).coerceAtLeast(0f) else start.left,
        top = if (grab.top) (start.top + delta.y).coerceAtMost(start.bottom - min.y).coerceAtLeast(0f) else start.top,
        right = if (grab.right) (start.right + delta.x).coerceAtLeast(start.left + min.x).coerceAtMost(1f) else start.right,
        bottom = if (grab.bottom) (start.bottom + delta.y).coerceAtLeast(start.top + min.y).coerceAtMost(1f) else start.bottom,
    )
    is Grab.New -> rectBetween(grab.anchor, (grab.anchor + delta).inPhoto())
}

// --- view ↔ photo -----------------------------------------------------------------------------

/** Where a point of the upright photo (0–1 on each side) appears after [rotation]. */
private fun turn(p: Offset, rotation: ImageRotation): Offset = when (rotation) {
    ImageRotation.NONE -> p
    ImageRotation.CW90 -> Offset(1f - p.y, p.x)
    ImageRotation.ROT180 -> Offset(1f - p.x, 1f - p.y)
    ImageRotation.CCW90 -> Offset(p.y, 1f - p.x)
}

/** The inverse of [turn]. */
private fun unturn(p: Offset, rotation: ImageRotation): Offset = when (rotation) {
    ImageRotation.CW90 -> turn(p, ImageRotation.CCW90)
    ImageRotation.CCW90 -> turn(p, ImageRotation.CW90)
    else -> turn(p, rotation)
}

/** [crop] of a [size] photo as a box on the photo as shown (the whole photo if `null`). */
internal fun cropToView(crop: ImageCrop?, rotation: ImageRotation, size: IntSize): Rect {
    val w = size.width.coerceAtLeast(1).toFloat()
    val h = size.height.coerceAtLeast(1).toFloat()
    val upright = crop?.let { Rect(it.x / w, it.y / h, (it.x + it.width) / w, (it.y + it.height) / h) }
        ?.intersect(WHOLE)
        ?.takeIf { it.width > 0f && it.height > 0f }
        ?: WHOLE
    return rectBetween(turn(upright.topLeft, rotation), turn(upright.bottomRight, rotation))
}

/** A box on the photo as shown, as a crop of a [size] photo (`null` if it keeps all of it). */
internal fun viewToCrop(view: Rect, rotation: ImageRotation, size: IntSize): ImageCrop? {
    val upright = rectBetween(unturn(view.topLeft, rotation), unturn(view.bottomRight, rotation))
    fun px(v: Float, n: Int) = (v.coerceIn(0f, 1f) * n).roundToInt()
    val (x0, x1) = px(upright.left, size.width) to px(upright.right, size.width)
    val (y0, y1) = px(upright.top, size.height) to px(upright.bottom, size.height)
    if (x0 == 0 && y0 == 0 && x1 == size.width && y1 == size.height) return null
    return ImageCrop(x = x0, y = y0, width = (x1 - x0).coerceAtLeast(1), height = (y1 - y0).coerceAtLeast(1))
}

private fun rectBetween(a: Offset, b: Offset) = Rect(min(a.x, b.x), min(a.y, b.y), max(a.x, b.x), max(a.y, b.y))

private fun Offset.inPhoto() = Offset(x.coerceIn(0f, 1f), y.coerceIn(0f, 1f))

private fun Offset.unscaled(box: Size) = Offset(x / box.width, y / box.height)

private fun Rect.scaled(box: Size) = Rect(left * box.width, top * box.height, right * box.width, bottom * box.height)

/** This upright photo turned the way it will print. */
private fun ImageBitmap.turned(rotation: ImageRotation): ImageBitmap {
    val degrees = when (rotation) {
        ImageRotation.NONE -> return this
        ImageRotation.CW90 -> 90f
        ImageRotation.ROT180 -> 180f
        ImageRotation.CCW90 -> 270f
    }
    val bitmap = asAndroidBitmap()
    val matrix = Matrix().apply { postRotate(degrees) }
    return Bitmap.createBitmap(bitmap, 0, 0, bitmap.width, bitmap.height, matrix, true).asImageBitmap()
}
