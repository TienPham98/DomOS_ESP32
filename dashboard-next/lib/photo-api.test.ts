import {
  deleteCloudPhoto,
  fetchCloudPhotos,
  uploadCloudPhoto,
} from "./photo-api";

describe("photo cloud API", () => {
  beforeEach(() => vi.restoreAllMocks());

  it("maps backend GIF and static photo metadata", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue({
      ok: true,
      json: async () => ({
        data: [
          {
            id: "ph-1",
            name: "cat.gif",
            url: "https://gateway.example/uploads/photos/photo_ph-1.gif",
            thumbnail_url: "https://gateway.example/uploads/photos/photo_ph-1.gif",
            media_type: "gif",
            width: 320,
            height: 240,
            size_bytes: 54321,
            created_at: "2026-12-14T00:00:00Z",
          },
          {
            id: "ph-2",
            name: "sunset.jpg",
            url: "https://gateway.example/uploads/photos/photo_ph-2.jpg",
            thumbnail_url: "https://gateway.example/uploads/photos/thumb_ph-2.jpg",
            media_type: "image",
            width: 320,
            height: 240,
            size_bytes: 12345,
            created_at: "2026-12-14T00:01:00Z",
          },
        ],
      }),
    }));

    const result = await fetchCloudPhotos();
    expect(result[0]).toMatchObject({ id: "ph-1", filename: "cat.gif", media_type: "gif", size: 54321 });
    expect(result[1]).toMatchObject({ id: "ph-2", filename: "sunset.jpg", media_type: "image", size: 12345 });
  });

  it("uploads and deletes through /api/photos", async () => {
    const fetchMock = vi.fn().mockResolvedValue({ ok: true, json: async () => ({ data: {} }) });
    vi.stubGlobal("fetch", fetchMock);
    const file = new File(["GIF89a"], "cat.gif", { type: "image/gif" });

    await uploadCloudPhoto(file);
    await deleteCloudPhoto("ph-1");

    expect(fetchMock).toHaveBeenNthCalledWith(1, "/api/photos", expect.objectContaining({ method: "POST" }));
    expect(fetchMock).toHaveBeenNthCalledWith(2, "/api/photos?id=ph-1", { method: "DELETE" });
  });
});
