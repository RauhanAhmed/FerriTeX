# CI and releases

Keep platform and architecture labels explicit. Smoke-test installed wheels
before publication, and keep publishing tag-only behind the PyPI environment.
Never make smoke tests optional to get a green run. Validate changes with
`actionlint` and run the release workflow in build-only mode before tagging.
