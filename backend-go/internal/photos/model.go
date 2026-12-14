package photos

import "time"

// Photo is an uploaded photo or animated GIF for the My Photos app,
// stored separately from wallpapers on the backend and synced to ESP32.
type Photo struct {
	ID           string    `gorm:"primaryKey" json:"id"`
	Name         string    `json:"name"`
	URL          string    `json:"url"`
	ThumbnailURL string    `json:"thumbnail_url"`
	MediaType    string    `json:"media_type"` // "gif" or "image"
	Width        int       `json:"width"`
	Height       int       `json:"height"`
	SizeBytes    int64     `json:"size_bytes"`
	CreatedAt    time.Time `json:"created_at"`
}
