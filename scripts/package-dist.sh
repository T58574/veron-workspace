#!/bin/bash
set -e

REPO_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_DIR"

VERSION=$(node -p "require('./package.json').version")
OUTPUT_DIR="$REPO_DIR/dist-releases"
mkdir -p "$OUTPUT_DIR"

echo "📦 [1/3] Сборка фронтенда (Vite + TypeScript)..."
npm run build

echo "🗜️  [2/3] Упаковка дистрибутива v${VERSION}..."
ZIP_NAME="veron-dist-v${VERSION}.zip"
cd "$REPO_DIR"
zip -rq "$OUTPUT_DIR/$ZIP_NAME" dist/
cp -f "$OUTPUT_DIR/$ZIP_NAME" "$OUTPUT_DIR/veron-dist-latest.zip"

echo "🧹 [3/3] Ротация старых архивов (сохраняем максимум 3 последних)..."
cd "$OUTPUT_DIR"
# Оставляем veron-dist-latest.zip и 3 самых свежих архива версий
ls -t veron-dist-v*.zip 2>/dev/null | tail -n +4 | xargs -r rm -f

echo "✅ Готово! Файлы в: $OUTPUT_DIR"
ls -lh "$OUTPUT_DIR"
