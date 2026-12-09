#!/bin/bash
set -euo pipefail

# The harness must receive Kubernetes' termination signal directly.
exec buzz-acp "$@"
