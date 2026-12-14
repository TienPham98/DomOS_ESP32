package photos

import (
	"bytes"
	"fmt"
	"image"
	"image/color"
	"image/draw"
	"image/gif"
	"image/jpeg"
	_ "image/png"
	"math"
	"net/url"
	"os"
	"path/filepath"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/google/uuid"
	"gorm.io/gorm"

	"github.com/domos/backend-go/pkg/response"
)

const (
	maxLCDWidth  = 320
	maxLCDHeight = 240
)

type Publisher interface {
	Publish(topic string, payload interface{}) error
}

type Handler struct {
	db           *gorm.DB
	uploadDir    string
	publicURL    string
	publicOrigin string
	publisher    Publisher
}

func NewHandler(db *gorm.DB, uploadDir, publicURL string, publisher Publisher) *Handler {
	publicOrigin := publicURL
	if parsed, err := url.Parse(publicURL); err == nil && parsed.Scheme != "" && parsed.Host != "" {
		publicOrigin = parsed.Scheme + "://" + parsed.Host
	}
	return &Handler{db: db, uploadDir: uploadDir, publicURL: publicURL, publicOrigin: publicOrigin, publisher: publisher}
}

func resizeBilinear(src image.Image, targetWidth, targetHeight int) *image.RGBA {
	dst := image.NewRGBA(image.Rect(0, 0, targetWidth, targetHeight))
	srcBounds := src.Bounds()
	srcW := srcBounds.Dx()
	srcH := srcBounds.Dy()

	if srcW == 0 || srcH == 0 {
		return dst
	}

	scaleX := float64(srcW) / float64(targetWidth)
	scaleY := float64(srcH) / float64(targetHeight)

	for y := 0; y < targetHeight; y++ {
		sy := (float64(y)+0.5)*scaleY - 0.5
		iy := int(math.Floor(sy))
		fy := sy - float64(iy)
		iy1 := iy
		iy2 := iy + 1
		if iy1 < 0 {
			iy1 = 0
		}
		if iy2 >= srcH {
			iy2 = srcH - 1
		}

		for x := 0; x < targetWidth; x++ {
			sx := (float64(x)+0.5)*scaleX - 0.5
			ix := int(math.Floor(sx))
			fx := sx - float64(ix)
			ix1 := ix
			ix2 := ix + 1
			if ix1 < 0 {
				ix1 = 0
			}
			if ix2 >= srcW {
				ix2 = srcW - 1
			}

			r11, g11, b11, a11 := src.At(srcBounds.Min.X+ix1, srcBounds.Min.Y+iy1).RGBA()
			r21, g21, b21, a21 := src.At(srcBounds.Min.X+ix2, srcBounds.Min.Y+iy1).RGBA()
			r12, g12, b12, a12 := src.At(srcBounds.Min.X+ix1, srcBounds.Min.Y+iy2).RGBA()
			r22, g22, b22, a22 := src.At(srcBounds.Min.X+ix2, srcBounds.Min.Y+iy2).RGBA()

			w11 := (1.0 - fx) * (1.0 - fy)
			w21 := fx * (1.0 - fy)
			w12 := (1.0 - fx) * fy
			w22 := fx * fy

			r := uint8(float64(r11>>8)*w11 + float64(r21>>8)*w21 + float64(r12>>8)*w12 + float64(r22>>8)*w22)
			g := uint8(float64(g11>>8)*w11 + float64(g21>>8)*w21 + float64(g12>>8)*w12 + float64(g22>>8)*w22)
			b := uint8(float64(b11>>8)*w11 + float64(b21>>8)*w21 + float64(b12>>8)*w12 + float64(b22>>8)*w22)
			a := uint8(float64(a11>>8)*w11 + float64(a21>>8)*w21 + float64(a12>>8)*w12 + float64(a22>>8)*w22)

			dst.SetRGBA(x, y, color.RGBA{R: r, G: g, B: b, A: a})
		}
	}
	return dst
}

// fitDimensions scales (w, h) to fit within (maxW, maxH) preserving aspect ratio.
func fitDimensions(w, h, maxW, maxH int) (int, int) {
	if w <= 0 || h <= 0 {
		return maxW, maxH
	}
	if w <= maxW && h <= maxH {
		return w, h
	}
	scaleW := float64(maxW) / float64(w)
	scaleH := float64(maxH) / float64(h)
	scale := math.Min(scaleW, scaleH)
	nw := int(math.Round(float64(w) * scale))
	nh := int(math.Round(float64(h) * scale))
	if nw < 1 {
		nw = 1
	}
	if nh < 1 {
		nh = 1
	}
	return nw, nh
}

// resizePalettedNearest scales a paletted frame to targetW x targetH while keeping its palette.
func resizePalettedNearest(src *image.Paletted, targetW, targetH int) *image.Paletted {
	dst := image.NewPaletted(image.Rect(0, 0, targetW, targetH), src.Palette)
	srcBounds := src.Bounds()
	srcW := srcBounds.Dx()
	srcH := srcBounds.Dy()
	if srcW <= 0 || srcH <= 0 {
		return dst
	}
	for y := 0; y < targetH; y++ {
		sy := y * srcH / targetH
		for x := 0; x < targetW; x++ {
			sx := x * srcW / targetW
			dst.SetColorIndex(x, y, src.ColorIndexAt(srcBounds.Min.X+sx, srcBounds.Min.Y+sy))
		}
	}
	return dst
}

// optimizeAnimatedGIF ensures the GIF fits within 320x240 and has a valid GIF89a
// header + global color table so LVGL's gifdec can decode every frame smoothly.
func optimizeAnimatedGIF(raw []byte) ([]byte, int, int, error) {
	decoded, err := gif.DecodeAll(bytes.NewReader(raw))
	if err != nil {
		return nil, 0, 0, err
	}
	if len(decoded.Image) == 0 {
		return nil, 0, 0, fmt.Errorf("gif contains no frames")
	}

	origW := decoded.Config.Width
	origH := decoded.Config.Height
	if origW <= 0 || origH <= 0 {
		origW = decoded.Image[0].Bounds().Dx()
		origH = decoded.Image[0].Bounds().Dy()
	}

	targetW, targetH := fitDimensions(origW, origH, maxLCDWidth, maxLCDHeight)
	needsResize := targetW != origW || targetH != origH
	hasGCT := decoded.Config.ColorModel != nil
	isGif89a := len(raw) >= 6 && bytes.Equal(raw[:6], []byte("GIF89a"))

	// If already within 320x240, GIF89a, and has a Global Color Table, keep raw bytes.
	if !needsResize && isGif89a && hasGCT {
		return raw, origW, origH, nil
	}

	// Composite each frame onto a full canvas, scale cleanly, and preserve palette & timing.
	fullCanvas := image.NewRGBA(image.Rect(0, 0, origW, origH))
	out := &gif.GIF{
		LoopCount: decoded.LoopCount,
		Delay:     make([]int, len(decoded.Image)),
		Disposal:  make([]byte, len(decoded.Image)),
		Image:     make([]*image.Paletted, len(decoded.Image)),
	}

	var globalPalette color.Palette
	if p, ok := decoded.Config.ColorModel.(color.Palette); ok && len(p) > 0 {
		globalPalette = p
	} else if len(decoded.Image[0].Palette) > 0 {
		globalPalette = decoded.Image[0].Palette
	}

	out.Config = image.Config{
		ColorModel: globalPalette,
		Width:      targetW,
		Height:     targetH,
	}

	for i, frame := range decoded.Image {
		var prevCanvas *image.RGBA
		disposal := byte(0)
		if i < len(decoded.Disposal) {
			disposal = decoded.Disposal[i]
		}
		if disposal == gif.DisposalPrevious {
			prevCanvas = image.NewRGBA(fullCanvas.Bounds())
			draw.Draw(prevCanvas, prevCanvas.Bounds(), fullCanvas, image.Point{}, draw.Src)
		}

		draw.Draw(fullCanvas, frame.Bounds(), frame, frame.Bounds().Min, draw.Over)

		palette := frame.Palette
		if len(palette) == 0 {
			palette = globalPalette
		}

		// Quantize/map composited frame to target size using its palette.
		var scaled *image.Paletted
		if needsResize {
			rgbaScaled := resizeBilinear(fullCanvas, targetW, targetH)
			scaled = image.NewPaletted(image.Rect(0, 0, targetW, targetH), palette)
			draw.Draw(scaled, scaled.Bounds(), rgbaScaled, image.Point{}, draw.Src)
		} else {
			scaled = image.NewPaletted(image.Rect(0, 0, targetW, targetH), palette)
			draw.Draw(scaled, scaled.Bounds(), fullCanvas, image.Point{}, draw.Src)
		}

		out.Image[i] = scaled
		if i < len(decoded.Delay) {
			out.Delay[i] = decoded.Delay[i]
		} else {
			out.Delay[i] = 10
		}
		out.Disposal[i] = gif.DisposalNone

		if disposal == gif.DisposalBackground {
			draw.Draw(fullCanvas, frame.Bounds(), image.Transparent, image.Point{}, draw.Src)
		} else if disposal == gif.DisposalPrevious && prevCanvas != nil {
			fullCanvas = prevCanvas
		}
	}

	var buf bytes.Buffer
	if err := gif.EncodeAll(&buf, out); err != nil {
		return nil, 0, 0, err
	}
	return buf.Bytes(), targetW, targetH, nil
}

func isGIFFile(filename string, header []byte) bool {
	if len(header) >= 6 && (bytes.Equal(header[:6], []byte("GIF89a")) || bytes.Equal(header[:6], []byte("GIF87a"))) {
		return true
	}
	return strings.EqualFold(filepath.Ext(filename), ".gif")
}

// Upload handles POST /api/photo (multipart/form-data, field "file").
// Supports animated GIFs (optimized to <=320x240) and static images (320x240 JPEG Q85).
func (h *Handler) Upload(c *fiber.Ctx) error {
	fileHeader, err := c.FormFile("file")
	if err != nil {
		return response.Error(c, fiber.StatusBadRequest, "file field is required")
	}

	id := uuid.NewString()
	photosDir := filepath.Join(h.uploadDir, "photos")
	if err := os.MkdirAll(photosDir, 0755); err != nil {
		return response.Error(c, fiber.StatusInternalServerError, "failed to create photos upload directory")
	}

	tempFile := filepath.Join(photosDir, fmt.Sprintf("raw_%s%s", id, filepath.Ext(fileHeader.Filename)))
	if err := c.SaveFile(fileHeader, tempFile); err != nil {
		return response.Error(c, fiber.StatusInternalServerError, "failed to save uploaded file")
	}
	defer os.Remove(tempFile)

	rawBytes, err := os.ReadFile(tempFile)
	if err != nil {
		return response.Error(c, fiber.StatusInternalServerError, "failed to read uploaded file")
	}

	var photo Photo

	if isGIFFile(fileHeader.Filename, rawBytes) {
		optBytes, w, hDim, gifErr := optimizeAnimatedGIF(rawBytes)
		if gifErr != nil {
			return response.Error(c, fiber.StatusBadRequest, fmt.Sprintf("invalid GIF file: %v", gifErr))
		}
		gifName := fmt.Sprintf("photo_%s.gif", id)
		gifPath := filepath.Join(photosDir, gifName)
		if err := os.WriteFile(gifPath, optBytes, 0644); err != nil {
			return response.Error(c, fiber.StatusInternalServerError, "failed to save optimized GIF")
		}
		fileURL := fmt.Sprintf("%s/%s", h.publicURL, gifName)
		photo = Photo{
			ID:           id,
			Name:         fileHeader.Filename,
			URL:          fileURL,
			ThumbnailURL: fileURL,
			MediaType:    "gif",
			Width:        w,
			Height:       hDim,
			SizeBytes:    int64(len(optBytes)),
			CreatedAt:    time.Now(),
		}
	} else {
		srcImg, _, decErr := image.Decode(bytes.NewReader(rawBytes))
		if decErr != nil {
			return response.Error(c, fiber.StatusBadRequest, "unsupported image format (use GIF, JPEG, or PNG)")
		}

		bgImg := resizeBilinear(srcImg, maxLCDWidth, maxLCDHeight)
		bgName := fmt.Sprintf("photo_%s.jpg", id)
		bgPath := filepath.Join(photosDir, bgName)
		bgOut, err := os.Create(bgPath)
		if err != nil {
			return response.Error(c, fiber.StatusInternalServerError, "failed to create optimized photo")
		}
		if err := jpeg.Encode(bgOut, bgImg, &jpeg.Options{Quality: 85}); err != nil {
			bgOut.Close()
			return response.Error(c, fiber.StatusInternalServerError, "failed to encode optimized JPEG")
		}
		bgOut.Close()

		var bgSizeBytes int64
		if fi, statErr := os.Stat(bgPath); statErr == nil && fi != nil {
			bgSizeBytes = fi.Size()
		}

		thumbImg := resizeBilinear(srcImg, 107, 80)
		thumbName := fmt.Sprintf("thumb_%s.jpg", id)
		thumbPath := filepath.Join(photosDir, thumbName)
		if thumbOut, thumbErr := os.Create(thumbPath); thumbErr == nil {
			_ = jpeg.Encode(thumbOut, thumbImg, &jpeg.Options{Quality: 80})
			thumbOut.Close()
		}

		photo = Photo{
			ID:           id,
			Name:         fileHeader.Filename,
			URL:          fmt.Sprintf("%s/%s", h.publicURL, bgName),
			ThumbnailURL: fmt.Sprintf("%s/%s", h.publicURL, thumbName),
			MediaType:    "image",
			Width:        maxLCDWidth,
			Height:       maxLCDHeight,
			SizeBytes:    bgSizeBytes,
			CreatedAt:    time.Now(),
		}
	}

	if err := h.db.Create(&photo).Error; err != nil {
		return response.Error(c, fiber.StatusInternalServerError, "failed to save photo metadata")
	}

	if h.publisher != nil {
		_ = h.publisher.Publish("domos/device/es3c28p-01/command", fiber.Map{
			"action":     "sync_photos",
			"new_id":     photo.ID,
			"new_url":    photo.URL,
			"media_type": photo.MediaType,
		})
	}

	return response.Success(c, fiber.StatusCreated, photo)
}

// Get returns photo metadata by ID.
func (h *Handler) Get(c *fiber.Ctx) error {
	var photo Photo
	if err := h.db.First(&photo, "id = ?", c.Params("id")).Error; err != nil {
		return response.Error(c, fiber.StatusNotFound, "photo not found")
	}
	return response.Success(c, fiber.StatusOK, photo)
}

// List returns all photos ordered newest first.
func (h *Handler) List(c *fiber.Ctx) error {
	var list []Photo
	if err := h.db.Order("created_at desc").Find(&list).Error; err != nil {
		return response.Error(c, fiber.StatusInternalServerError, "failed to list photos")
	}
	return response.Success(c, fiber.StatusOK, list)
}

// GetSlideshow returns photo URLs for ESP32 My Photos preloader (10s auto-rotate).
func (h *Handler) GetSlideshow(c *fiber.Ctx) error {
	var list []Photo
	if err := h.db.Order("created_at desc").Find(&list).Error; err != nil {
		return response.Error(c, fiber.StatusInternalServerError, "failed to fetch photo slideshow list")
	}
	urls := make([]string, len(list))
	for i, p := range list {
		if len(p.URL) > 7 && (p.URL[:7] == "http://" || (len(p.URL) > 8 && p.URL[:8] == "https://")) {
			urls[i] = p.URL
		} else if len(p.URL) > 0 && p.URL[0] == '/' {
			urls[i] = fmt.Sprintf("%s%s", h.publicOrigin, p.URL)
		} else {
			urls[i] = fmt.Sprintf("%s/%s", h.publicOrigin, p.URL)
		}
	}
	return response.Success(c, fiber.StatusOK, fiber.Map{
		"count":        len(urls),
		"interval_sec": 10,
		"photos":       urls,
	})
}

// Delete removes a photo record and its associated files.
func (h *Handler) Delete(c *fiber.Ctx) error {
	var photo Photo
	if err := h.db.First(&photo, "id = ?", c.Params("id")).Error; err == nil {
		photosDir := filepath.Join(h.uploadDir, "photos")
		_ = os.Remove(filepath.Join(photosDir, fmt.Sprintf("photo_%s.gif", photo.ID)))
		_ = os.Remove(filepath.Join(photosDir, fmt.Sprintf("photo_%s.jpg", photo.ID)))
		_ = os.Remove(filepath.Join(photosDir, fmt.Sprintf("thumb_%s.jpg", photo.ID)))
		_ = h.db.Delete(&photo)

		if h.publisher != nil {
			_ = h.publisher.Publish("domos/device/es3c28p-01/command", fiber.Map{
				"action":      "sync_photos",
				"deleted_id":  photo.ID,
				"deleted_url": photo.URL,
			})
		}
	}
	return response.Success(c, fiber.StatusOK, fiber.Map{"deleted": true})
}
