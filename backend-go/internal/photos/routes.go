package photos

import "github.com/gofiber/fiber/v2"

// RegisterRoutes wires up /api/photo(s) endpoints.
func RegisterRoutes(router fiber.Router, h *Handler) {
	router.Get("/photos", h.List)
	router.Get("/photos/slideshow", h.GetSlideshow)
	router.Post("/photo", h.Upload)
	router.Get("/photo/:id", h.Get)
	router.Delete("/photo/:id", h.Delete)
}
