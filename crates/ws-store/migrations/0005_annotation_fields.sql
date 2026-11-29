-- Template fields filled in on a note (JSON object), e.g. {"hair": "covered", "items": ["ring"]}.
ALTER TABLE annotations ADD COLUMN fields TEXT;
