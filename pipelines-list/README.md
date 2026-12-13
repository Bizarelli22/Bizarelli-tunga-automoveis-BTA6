# pipelines-list

This directory is reserved for optional, user-generated pipeline state manifests (containing only
graphics state descriptors and container hashes — never shader binaries or proprietary assets):

- `created-pipelines.bin`: pipeline state descriptors indexed by container hash (blend, rasterizer,
  depth-stencil, formats, topology, and input layout semantics). Contains no executable shader code.
- `quad-pipelines.txt`: hash keys of pipelines drawn with a quad-mask variant.

Never commit `created-shaders.bin` or any compiled shader caches here. Each user generates their
own local cache from their own environment at runtime (`LARP_CACHE_DIR`).
