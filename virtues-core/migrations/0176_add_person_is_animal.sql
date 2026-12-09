-- 0176_add_person_is_animal
--
-- A pet, or any animal in your life, is a row in wiki_people
-- (agents/build/ontology.md). Nothing told such a row from a human's, so the
-- day cover refused your dog as a person, and the wiki editor wrote its
-- article as a relationship between people. `is_animal` is set from the
-- person's page. The animal's article says how it looks, and the cover
-- reads that line when the animal is its subject
-- (agents/plan/day-cover-plan.md, slice 3).

ALTER TABLE wiki_people ADD COLUMN is_animal boolean NOT NULL DEFAULT false;
