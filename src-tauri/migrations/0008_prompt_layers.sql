ALTER TABLE conversations ADD COLUMN project_version_id TEXT REFERENCES prompt_versions(id);
ALTER TABLE conversations ADD COLUMN memory_version_id TEXT REFERENCES prompt_versions(id);
