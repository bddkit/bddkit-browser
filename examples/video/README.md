# Recording a session

Two stands that record every browser session of a run, and the suite that goes with each. Both use a Selenium Grid with a recorder next to the browser, one file per session. The configuration keys are described under Session video in the main `README.md`.

| Stand | The Grid leaves the file | Suite |
|---|---|---|
| `docker-compose.yml` | in a mounted folder | `folder.yaml` |
| `k8s-minio.yaml` | in a MinIO bucket, uploaded by the recorder | `minio.yaml`, `copy` or `link` |

The browser image and the recorder image come from one docker-selenium release (`4.27.0-20241204` and `ffmpeg-7.1-20241204`). Raise them together.

Three things hold for both stands:

- The browser runs with `headless: false`. The recorder films the screen of the node, and a headless browser draws nothing on it.
- The recorder starts when the Grid sees a session, so the video can start one or two seconds after the first step.
- The page under test must be reachable from the browser, which does not run on your machine. The demo site listens on `127.0.0.1` unless told otherwise, so start it on an address the stand can reach: `cargo run --release --example site -- --host <address>`. A site on `0.0.0.0` is open to your network. For an application of your own, point `APP_URL` at it and replace the feature file.

## Mounted folder, with docker compose

```bash
mkdir -p /tmp/videos && chmod a+rwx /tmp/videos
docker compose -f examples/video/docker-compose.yml up -d --wait
# in a second terminal: cargo run --release --example site -- --host 0.0.0.0
APP_URL=http://host.docker.internal:3000 bddkit run --config examples/video/folder.yaml examples/features/login.feature
docker compose -f examples/video/docker-compose.yml down
```

The node answers on port 4445. The recorder shares the network of the node, so it reads the screen over `localhost`, and writes `<session id>.mp4` to the folder you mount at `/videos`. The suite reads that folder as `video.from`, copies the file into the run's artifacts and deletes the source.

The recorder runs as user 1200. The folder must let that user create files and your user delete them, which is why the commands above open it with `chmod a+rwx`. When your user cannot delete there, the file is still returned and the failed delete is a warning on the file.

`VIDEOS_DIR` moves the folder, for the stand and for the suite. The compose file itself has not been run. Its images, variables and folder rules were run as a pod, see the next section.

## Kubernetes with MinIO

```bash
kubectl apply -f examples/video/k8s-minio.yaml
kubectl -n bddkit-video wait --for=condition=Ready --timeout=600s pod/minio pod/grid
# in a second terminal: cargo run --release --example site -- --host <address of the node>
APP_URL=http://<address of the node>:3000 bddkit run --config examples/video/minio.yaml examples/features/login.feature
kubectl delete namespace bddkit-video
```

The manifest holds a `minio` pod with a `videos` bucket and a `grid` pod. The `grid` pod has two containers: the browser, and the recorder that reads its screen over `localhost`. When a session ends, the recorder uploads `<session id>.mp4` to the bucket with rclone, in path style, and removes its local file.

The Grid answers on port 4445 of the node and MinIO on port 9200, both through `hostPort`. Change `bddkit` and `bddkit-secret` in both pods and in `minio.yaml`. The MinIO image is pinned by digest. For another S3 store, change the endpoint and the keys in the `RCLONE_CONFIG_S3_` variables of the `grid` pod and the `from` and `s3` keys of the suite. Only MinIO was tried.

The `from` of the suite is the address of the bucket as the machine that runs `bddkit` reaches it, not the address inside the cluster. That matters most for `link`: the presigned address is made from that host, and the viewer's browser must be able to open it.

`VIDEO_MODE` picks how the file is returned:

- `copy` (the default) waits for the file, streams it into the run's artifacts as `video.mp4` and deletes the object from the bucket.
- `link` returns the presigned address at once and fetches nothing. The object lands in the bucket a second or two after the session closes, so open the link after that.
