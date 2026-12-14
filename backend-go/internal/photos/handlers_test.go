package photos

import (
	"bytes"
	"encoding/json"
	"image"
	"image/color"
	"image/gif"
	"image/png"
	"mime/multipart"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/glebarez/sqlite"
	"github.com/gofiber/fiber/v2"
	"gorm.io/gorm"
)

func photoTestDB(t *testing.T) *gorm.DB {
	t.Helper()
	db, err := gorm.Open(sqlite.Open("file:"+t.Name()+"?mode=memory&cache=shared"), &gorm.Config{})
	if err != nil {
		t.Fatal(err)
	}
	if err := db.AutoMigrate(&Photo{}); err != nil {
		t.Fatal(err)
	}
	return db
}

func makeTestGIF(t *testing.T, w, h, frames int) []byte {
	t.Helper()
	palette := color.Palette{
		color.RGBA{R: 0, G: 0, B: 0, A: 255},
		color.RGBA{R: 255, G: 0, B: 0, A: 255},
		color.RGBA{R: 0, G: 255, B: 0, A: 255},
	}
	anim := &gif.GIF{
		Config: image.Config{ColorModel: palette, Width: w, Height: h},
	}
	for i := 0; i < frames; i++ {
		img := image.NewPaletted(image.Rect(0, 0, w, h), palette)
		idx := uint8((i % 2) + 1)
		for y := 0; y < h; y++ {
			for x := 0; x < w; x++ {
				img.SetColorIndex(x, y, idx)
			}
		}
		anim.Image = append(anim.Image, img)
		anim.Delay = append(anim.Delay, 10)
	}
	var buf bytes.Buffer
	if err := gif.EncodeAll(&buf, anim); err != nil {
		t.Fatal(err)
	}
	return buf.Bytes()
}

func makeMultipartUpload(t *testing.T, filename string, data []byte) (*bytes.Buffer, string) {
	t.Helper()
	var body bytes.Buffer
	writer := multipart.NewWriter(&body)
	part, err := writer.CreateFormFile("file", filename)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := part.Write(data); err != nil {
		t.Fatal(err)
	}
	if err := writer.Close(); err != nil {
		t.Fatal(err)
	}
	return &body, writer.FormDataContentType()
}

func TestUploadAnimatedGIFPreservesAnimationAndFitsLCD(t *testing.T) {
	db := photoTestDB(t)
	dir := t.TempDir()
	app := fiber.New()
	RegisterRoutes(app.Group("/api"), NewHandler(db, dir, "https://api.example/uploads/photos", nil))

	rawGIF := makeTestGIF(t, 640, 480, 3)
	body, contentType := makeMultipartUpload(t, "cat.gif", rawGIF)
	req := httptest.NewRequest("POST", "/api/photo", body)
	req.Header.Set("Content-Type", contentType)

	resp, err := app.Test(req)
	if err != nil {
		t.Fatal(err)
	}
	if resp.StatusCode != 201 {
		t.Fatalf("expected 201, got %d", resp.StatusCode)
	}

	var envelope struct {
		Data Photo `json:"data"`
	}
	if err := json.NewDecoder(resp.Body).Decode(&envelope); err != nil {
		t.Fatal(err)
	}
	p := envelope.Data
	if p.MediaType != "gif" {
		t.Fatalf("expected media_type=gif, got %q", p.MediaType)
	}
	if p.Width > 320 || p.Height > 240 {
		t.Fatalf("expected GIF resized within 320x240, got %dx%d", p.Width, p.Height)
	}
	if !strings.HasSuffix(p.URL, ".gif") {
		t.Fatalf("expected .gif URL, got %s", p.URL)
	}

	savedBytes, err := os.ReadFile(filepath.Join(dir, "photos", "photo_"+p.ID+".gif"))
	if err != nil {
		t.Fatal(err)
	}
	decoded, err := gif.DecodeAll(bytes.NewReader(savedBytes))
	if err != nil {
		t.Fatalf("saved GIF could not be decoded: %v", err)
	}
	if len(decoded.Image) != 3 {
		t.Fatalf("expected 3 frames preserved, got %d", len(decoded.Image))
	}
}

func TestUploadStaticImageAndDelete(t *testing.T) {
	db := photoTestDB(t)
	dir := t.TempDir()
	app := fiber.New()
	RegisterRoutes(app.Group("/api"), NewHandler(db, dir, "https://api.example/uploads/photos", nil))

	src := image.NewRGBA(image.Rect(0, 0, 100, 80))
	var pngBuf bytes.Buffer
	if err := png.Encode(&pngBuf, src); err != nil {
		t.Fatal(err)
	}
	body, contentType := makeMultipartUpload(t, "sunset.png", pngBuf.Bytes())
	req := httptest.NewRequest("POST", "/api/photo", body)
	req.Header.Set("Content-Type", contentType)

	resp, err := app.Test(req)
	if err != nil {
		t.Fatal(err)
	}
	if resp.StatusCode != 201 {
		t.Fatalf("expected 201, got %d", resp.StatusCode)
	}

	var envelope struct {
		Data Photo `json:"data"`
	}
	if err := json.NewDecoder(resp.Body).Decode(&envelope); err != nil {
		t.Fatal(err)
	}
	if envelope.Data.MediaType != "image" || !strings.HasSuffix(envelope.Data.URL, ".jpg") {
		t.Fatalf("unexpected static photo metadata: %+v", envelope.Data)
	}

	delResp, err := app.Test(httptest.NewRequest("DELETE", "/api/photo/"+envelope.Data.ID, nil))
	if err != nil || delResp.StatusCode != 200 {
		t.Fatalf("delete failed: err=%v status=%v", err, delResp.StatusCode)
	}
	if _, err := os.Stat(filepath.Join(dir, "photos", "photo_"+envelope.Data.ID+".jpg")); !os.IsNotExist(err) {
		t.Fatalf("expected photo file to be deleted")
	}
}

func TestPhotoSlideshowNormalizesURLsAndReturnsInterval(t *testing.T) {
	db := photoTestDB(t)
	db.Create(&Photo{ID: "p1", URL: "/uploads/photos/photo_p1.gif", MediaType: "gif", CreatedAt: time.Now()})
	db.Create(&Photo{ID: "p2", URL: "https://cdn.example/photo_p2.jpg", MediaType: "image", CreatedAt: time.Now().Add(time.Second)})
	app := fiber.New()
	app.Get("/api/photos/slideshow", NewHandler(db, t.TempDir(), "https://api.example/uploads/photos", nil).GetSlideshow)
	resp, _ := app.Test(httptest.NewRequest("GET", "/api/photos/slideshow", nil))

	var envelope struct {
		Data struct {
			Count       int      `json:"count"`
			IntervalSec int      `json:"interval_sec"`
			Photos      []string `json:"photos"`
		} `json:"data"`
	}
	if err := json.NewDecoder(resp.Body).Decode(&envelope); err != nil {
		t.Fatal(err)
	}
	if envelope.Data.Count != 2 || envelope.Data.IntervalSec != 10 {
		t.Fatalf("unexpected slideshow response: %+v", envelope.Data)
	}
	if envelope.Data.Photos[1] != "https://api.example/uploads/photos/photo_p1.gif" {
		t.Fatalf("relative URL was not normalized: %+v", envelope.Data.Photos)
	}
}
