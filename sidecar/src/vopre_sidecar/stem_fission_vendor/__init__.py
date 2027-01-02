"""
Inference code of Stem Fission (https://github.com/facebookresearch/stem-fission, 68b464e), MIT: see
LICENSE.txt and LICENSE_PupuM2D.txt. Changed from upstream: relative imports, only v1-Small, weights are
read from a folder instead of downloaded, and a tqdm around the chunk loop so progress can be reported.
"""
