-- The OpenID Connect account a user signs in with. `sub` is only unique
-- within its issuer, so the pair is the key.
ALTER TABLE tabula.users
  ADD COLUMN oidc_issuer  text,
  ADD COLUMN oidc_subject text,
  ADD CONSTRAINT users_oidc_pair CHECK ((oidc_issuer IS NULL) = (oidc_subject IS NULL));
CREATE UNIQUE INDEX users_oidc_key ON tabula.users (oidc_issuer, oidc_subject)
  WHERE oidc_subject IS NOT NULL;
