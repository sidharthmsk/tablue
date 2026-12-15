# File storage

Attachment fields hold files. Tablue keeps each file's name, size and type in
Postgres (`tabula.files`) and its bytes in a **store**: a folder on the server's
disk by default, or any S3-compatible bucket (AWS S3, Cloudflare R2, Backblaze
B2, MinIO and so on).

Everything is configured with environment variables. With none set, files go
to `data/files` under the working directory.

## Settings

| Variable | Default | What it does |
| --- | --- | --- |
| `FILES_DIR` | `data/files` | Folder for files when no bucket is set. Put it on a persistent volume in production. |
| `FILES_MAX_MB` | `50` | Largest upload, in megabytes. |
| `S3_BUCKET` | (unset) | Setting it stores files in this bucket instead of `FILES_DIR`. |
| `S3_ACCESS_KEY_ID` | (required with a bucket) | Access key. `AWS_ACCESS_KEY_ID` works too. |
| `S3_SECRET_ACCESS_KEY` | (required with a bucket) | Secret key. `AWS_SECRET_ACCESS_KEY` works too. |
| `S3_REGION` | `us-east-1` | Signing region. `AWS_REGION` works too. R2 uses `auto`. |
| `S3_ENDPOINT` | AWS: `https://s3.<region>.amazonaws.com` | The provider's endpoint, for anything other than AWS. |
| `S3_PATH_STYLE` | `false` | `true` puts the bucket in the path (`endpoint/bucket/key`) instead of the host name. MinIO usually needs it. |
| `S3_PREFIX` | (none) | A folder inside the bucket, such as `tablue/`, when the bucket is shared. |
| `S3_PRESIGNED_DOWNLOADS` | `false` | `true` sends downloads straight to the bucket with a link signed for 5 minutes. Otherwise the server streams them. |

Keys never appear in logs. Keep them in your secret store or an env file that
isn't committed.

### Downloads stay behind sign-in

Every download goes through `GET /api/files/{id}`, which needs a session.
The server either streams the file itself, or, with
`S3_PRESIGNED_DOWNLOADS=true`, answers with a redirect to a short-lived signed
URL so the bytes come from the bucket. The bucket itself should stay private:
don't make it public, and don't give it a public URL.

Files that could run script in the page (HTML, SVG and so on) always download
instead of opening, and inline files get a locked-down
`Content-Security-Policy`.

## Examples

AWS S3:

```sh
S3_BUCKET=my-tablue-files
S3_REGION=eu-west-1
S3_ACCESS_KEY_ID=...
S3_SECRET_ACCESS_KEY=...
```

Cloudflare R2:

```sh
S3_BUCKET=tablue
S3_REGION=auto
S3_ENDPOINT=https://<account-id>.r2.cloudflarestorage.com
S3_ACCESS_KEY_ID=...
S3_SECRET_ACCESS_KEY=...
```

Backblaze B2 (S3 API):

```sh
S3_BUCKET=tablue
S3_REGION=us-west-004
S3_ENDPOINT=https://s3.us-west-004.backblazeb2.com
S3_ACCESS_KEY_ID=<keyID>
S3_SECRET_ACCESS_KEY=<applicationKey>
```

MinIO:

```sh
S3_BUCKET=tablue
S3_ENDPOINT=http://minio:9000
S3_PATH_STYLE=true
S3_ACCESS_KEY_ID=...
S3_SECRET_ACCESS_KEY=...
```

## Moving files from disk to a bucket

Set the bucket variables, keep `FILES_DIR` pointing at the old folder (or leave
it unset for `data/files`), and run:

```sh
tabula-server copy-files
```

It copies every file Tablue knows about, including private PDF thumbnails, from
the folder to the bucket and skips objects already there, so it's safe to run
again after an interruption. It doesn't delete anything from the folder. Once
it reports no missing files, restart the server with the bucket variables.

## Testing against a real bucket

`crates/tabula-core/tests/files.rs` has an S3 round trip that runs when these
are set, and is skipped otherwise:

```sh
TABULA_TEST_S3_ENDPOINT=http://127.0.0.1:9000
TABULA_TEST_S3_BUCKET=tablue-test   # created if missing; the test deletes the objects it writes
TABULA_TEST_S3_ACCESS_KEY_ID=...
TABULA_TEST_S3_SECRET_ACCESS_KEY=...
TABULA_TEST_S3_PATH_STYLE=true
cargo test -p tabula-core --test files
```

Point it at a throwaway bucket on a local MinIO or similar, never at a
production one.

## Document library

Click **Documents** on Home to create or open the built-in document library.
It uses ordinary Tablue tables for documents, correspondents, and tags, so
files keep the same disk or S3 storage, permissions, and downloads as other
attachments.

The Documents table has an **Upload files** button and accepts dropped files.
Each file creates one record whose title comes from the file name.

The server extracts searchable text from plain-text files and PDFs. PDF
extraction needs `pdftotext`, which the runtime image installs through
`poppler-utils`. Other file types stay searchable by name and metadata.
Extracted text is capped at 100,000 characters per file and is not returned by
the files API. OCR for scanned documents is not included.

PDF uploads also get a private first-page PNG thumbnail, generated with
`pdftoppm`. The record panel previews PDFs, images, and plain text; galleries
use the thumbnail as the document cover. Text previews use the same-origin,
capped `GET /api/files/{id}/text` route, so they work with presigned S3
downloads and don't require bucket CORS. File chips show whether text is
indexed, still extracting, unsupported, or failed.

