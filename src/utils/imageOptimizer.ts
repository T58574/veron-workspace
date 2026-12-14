/**
 * Image Optimizer for Veron AI Pairing
 * 
 * - Downscales screenshots to token-efficient dimensions (max 1920x1080)
 * - Converts heavy uncompressed PNGs to lightweight WebP (88% quality)
 * - Computes multimodal vision token estimates (Gemini / Claude 768px tile math)
 * - Extracts images from Clipboard and Drag-and-Drop events
 */

export interface OptimizeOptions {
  maxWidth?: number;
  maxHeight?: number;
  quality?: number;
  format?: 'image/webp' | 'image/jpeg' | 'image/png';
}

export interface OptimizedImageResult {
  blob: Blob;
  base64: string;
  width: number;
  height: number;
  originalSize: number;
  optimizedSize: number;
  savedPercent: number;
  extension: string;
  estimatedTokens: number;
}

/**
 * Calculates multimodal vision token cost based on standard 768x768 tiling
 * (Used by Gemini 1.5/2.0/3.0, Claude 3.5 Sonnet, and GPT-4o tile grids).
 * Each 768x768 patch costs ~258 tokens + 1 overview tile.
 */
export function estimateVisionTokens(width: number, height: number): number {
  const tileX = Math.ceil(width / 768);
  const tileY = Math.ceil(height / 768);
  const totalTiles = tileX * tileY + 1; // patches + overview
  return totalTiles * 258;
}

/**
 * Formats token count into human readable badge (e.g. ~1.2k tokens)
 */
export function formatTokenEstimate(tokens: number): string {
  if (tokens >= 1000) {
    return `~${(tokens / 1000).toFixed(1)}k tokens`;
  }
  return `~${tokens} tokens`;
}


/**
 * Optimizes an image for AI consumption:
 * 1. Resizes to max bounds (default 1920x1080) while preserving aspect ratio
 * 2. Encodes to high-quality WebP (0.88) to preserve sharp 10-12pt monospace fonts
 * 3. Returns base64, blob, compression stats, and token metrics
 */
export async function optimizeImageForAi(
  fileOrBlob: File | Blob,
  options: OptimizeOptions = {}
): Promise<OptimizedImageResult> {
  const maxWidth = options.maxWidth ?? 1920;
  const maxHeight = options.maxHeight ?? 1080;
  const quality = options.quality ?? 0.88;
  const format = options.format ?? 'image/webp';
  const originalSize = fileOrBlob.size;

  // 1. Create an ImageBitmap or HTMLImageElement
  let imgWidth = 0;
  let imgHeight = 0;
  let source: ImageBitmap | HTMLImageElement;

  if (typeof createImageBitmap === 'function') {
    source = await createImageBitmap(fileOrBlob);
    imgWidth = source.width;
    imgHeight = source.height;
  } else {
    source = await new Promise<HTMLImageElement>((resolve, reject) => {
      const img = new window.Image();
      const url = URL.createObjectURL(fileOrBlob);
      img.onload = () => {
        URL.revokeObjectURL(url);
        resolve(img);
      };
      img.onerror = (err) => {
        URL.revokeObjectURL(url);
        reject(err);
      };
      img.src = url;
    });
    imgWidth = source.naturalWidth;
    imgHeight = source.naturalHeight;
  }

  // 2. Compute proportional scale (never upscale small images)
  let targetWidth = imgWidth;
  let targetHeight = imgHeight;

  if (targetWidth > maxWidth || targetHeight > maxHeight) {
    const ratio = Math.min(maxWidth / targetWidth, maxHeight / targetHeight);
    targetWidth = Math.round(targetWidth * ratio);
    targetHeight = Math.round(targetHeight * ratio);
  }

  // 3. Render onto high-quality canvas
  const canvas = document.createElement('canvas');
  canvas.width = targetWidth;
  canvas.height = targetHeight;
  const ctx = canvas.getContext('2d');

  if (!ctx) {
    throw new Error('Failed to create 2D canvas context for image optimization');
  }

  // Enable high-quality smoothing for sharp IDE & terminal fonts
  ctx.imageSmoothingEnabled = true;
  ctx.imageSmoothingQuality = 'high';
  ctx.drawImage(source, 0, 0, targetWidth, targetHeight);

  // Close ImageBitmap to free GPU memory immediately
  if ('close' in source && typeof source.close === 'function') {
    source.close();
  }

  // 4. Encode to target format (WebP with fallback)
  let resultBlob: Blob | null = await new Promise<Blob | null>((resolve) => {
    canvas.toBlob(resolve, format, quality);
  });

  let extension = 'webp';
  if (!resultBlob || resultBlob.type !== format) {
    // If WebP is not supported by current webview, fallback to JPEG
    resultBlob = await new Promise<Blob | null>((resolve) => {
      canvas.toBlob(resolve, 'image/jpeg', quality);
    });
    extension = 'jpg';
  }

  if (!resultBlob) {
    // Ultimate fallback: keep original blob
    resultBlob = fileOrBlob;
    extension = fileOrBlob.type.includes('png') ? 'png' : 'webp';
  }

  // 5. Convert blob to base64 data URL
  const base64 = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result as string);
    reader.onerror = reject;
    reader.readAsDataURL(resultBlob);
  });

  const optimizedSize = resultBlob.size;
  const savedPercent = originalSize > 0 
    ? Math.max(0, Math.round(((originalSize - optimizedSize) / originalSize) * 100))
    : 0;

  const estimatedTokens = estimateVisionTokens(targetWidth, targetHeight);

  return {
    blob: resultBlob,
    base64,
    width: targetWidth,
    height: targetHeight,
    originalSize,
    optimizedSize,
    savedPercent,
    extension,
    estimatedTokens,
  };
}

/**
 * Extracts image files from DataTransfer (drag-and-drop or clipboard event)
 */
export function extractImageFiles(dataTransfer: DataTransfer | null): File[] {
  if (!dataTransfer) return [];
  const files: File[] = [];

  // Check files list first
  if (dataTransfer.files && dataTransfer.files.length > 0) {
    for (let i = 0; i < dataTransfer.files.length; i++) {
      const f = dataTransfer.files[i];
      if (f.type.startsWith('image/') || /\.(png|jpe?g|webp|gif|bmp|svg)$/i.test(f.name)) {
        files.push(f);
      }
    }
  }

  // Check items if files was empty (standard clipboard fallback)
  if (files.length === 0 && dataTransfer.items) {
    for (let i = 0; i < dataTransfer.items.length; i++) {
      const item = dataTransfer.items[i];
      if (item.type.startsWith('image/')) {
        const file = item.getAsFile();
        if (file) files.push(file);
      }
    }
  }

  return files;
}

export interface ClipboardImageReadResult {
  files: File[];
  readable: boolean;
  hadItems: boolean;
}

/**
 * Reads image files from navigator.clipboard API and reports whether the API
 * was actually permitted/available so callers can fall back to the native backend.
 */
export async function readClipboardImagesDetailed(): Promise<ClipboardImageReadResult> {
  if (!navigator.clipboard?.read) {
    return { files: [], readable: false, hadItems: false };
  }
  try {
    const items = await navigator.clipboard.read();
    const files: File[] = [];
    for (const item of items) {
      const imageType = item.types.find((t) => t.startsWith('image/'));
      if (imageType) {
        const blob = await item.getType(imageType);
        const ext = imageType.includes('webp') ? 'webp' : imageType.includes('jpeg') ? 'jpg' : 'png';
        const file = new File([blob], `screenshot_${Date.now()}.${ext}`, { type: imageType });
        files.push(file);
      }
    }
    return { files, readable: true, hadItems: items.length > 0 };
  } catch (e) {
    console.warn('[Veron] navigator.clipboard.read failed, trying backend fallback:', e);
    return { files: [], readable: false, hadItems: false };
  }
}

/**
 * Reads image files from navigator.clipboard API if available
 */
export async function readClipboardImages(): Promise<File[]> {
  const { files } = await readClipboardImagesDetailed();
  return files;
}
