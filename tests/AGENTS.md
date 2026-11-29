# Tests and fixtures

Exercise real PDF output. Prefer assertions on content, page counts and error
fields to checking only the PDF header. Keep tests portable and distinguish
internal golden regressions from comparisons with an independent TeX engine.
