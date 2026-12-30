-- SPDX-FileCopyrightText: 2026 falkOSS – Falcon Lake Open Source Software gUG (haftungsbeschränkt) i. G. and the verkodo contributors
-- SPDX-License-Identifier: MIT
-- What the Rust written by verkodo stands on, in Lean: `none` is an error of the Rust, `some x` its value.
namespace verkodo.rust

/-- The Rust gives nothing but `s`: an error, or `s`. -/
def Is {α : Type} (o : Option α) (s : α) : Prop := ∀ v, o = some v → v = s

/-- A whole number that has to fit into `Int`. -/
def fits (x : ℤ) : Option ℤ := if -(2 ^ BITS) ≤ x ∧ x < 2 ^ BITS then some x else none
/-- A whole amount of a unit that has to fit into `Int`. -/
def fitsQ (x : ℚ) : Option ℚ := if -(2 ^ BITS) ≤ x ∧ x < 2 ^ BITS then some x else none
/-- A fraction whose numerator and denominator, in lowest terms, have to fit into `i128`. The Rust may fail for a number
that does fit, at one on the way to it; an error more is allowed everywhere. -/
def fitsF (x : ℚ) : Option ℚ := if -(2 ^ 127) ≤ x.num ∧ x.num < 2 ^ 127 ∧ x.den < 2 ^ 127 then some x else none

/-- `x && y`, where `y` is computed only if `x` holds. -/
def and (x y : Option Bool) : Option Bool := x.bind fun a => bif a then y else some false
/-- `x || y`, where `y` is computed only if `x` does not hold. -/
def or (x y : Option Bool) : Option Bool := x.bind fun a => bif a then some true else y
def choose {α : Type} (c : Option Bool) (x y : Option α) : Option α := c.bind fun a => bif a then x else y
def map {α β : Type} (f : α → β) (x : Option α) : Option β := x.bind fun a => some (f a)
def map2 {α β γ : Type} (f : α → β → γ) (x : Option α) (y : Option β) : Option γ :=
  x.bind fun a => y.bind fun b => some (f a b)
/-- A computation whose result has to fit. -/
def fit2 {α β γ : Type} (fit : γ → Option γ) (f : α → β → γ) (x : Option α) (y : Option β) : Option γ :=
  x.bind fun a => y.bind fun b => fit (f a b)
def fit1 {α β : Type} (fit : β → Option β) (f : α → β) (x : Option α) : Option β := x.bind fun a => fit (f a)
def fit3 {α β γ δ : Type} (fit : δ → Option δ) (f : α → β → γ → δ) (x : Option α) (y : Option β) (z : Option γ) :
    Option δ :=
  x.bind fun a => y.bind fun b => z.bind fun c => fit (f a b c)
/-- Dividing and rounding: an error for a divisor or step of zero. -/
def quotient {α : Type} [Zero α] [DecidableEq α] (fit : α → Option α) (f : α → α → α) (x y : Option α) : Option α :=
  x.bind fun a => y.bind fun b => if b = 0 then none else fit (f a b)

def any {α : Type} (p : α → Option Bool) : List α → Option Bool
  | [] => some false
  | x :: xs => (p x).bind fun a => bif a then some true else any p xs
def all {α : Type} (p : α → Option Bool) : List α → Option Bool
  | [] => some true
  | x :: xs => (p x).bind fun a => bif a then all p xs else some false
def countFrom {α : Type} (p : α → Option Bool) : List α → ℤ → Option ℤ
  | [], n => some n
  | x :: xs, n => (p x).bind fun a => countFrom p xs (bif a then n + 1 else n)
def sumFrom {α β : Type} [Add β] (fit : β → Option β) (p : α → Option Bool) (f : α → Option β) :
    List α → β → Option β
  | [], n => some n
  | x :: xs, n => (p x).bind fun a =>
      bif a then ((f x).bind fun b => fit (n + b)).bind (sumFrom fit p f xs) else sumFrom fit p f xs n

/-- The values of the elements for which `p` holds. -/
def collect {α β : Type} (p : α → Option Bool) (f : α → Option β) : List α → Option (List β)
  | [] => some []
  | x :: xs => (p x).bind fun a =>
      bif a then (f x).bind fun b => (collect p f xs).bind fun l => some (b :: l) else collect p f xs

/-- The first element for each value of `key`, in order. -/
def distinct {α κ : Type} [DecidableEq κ] (key : α → κ) : List α → List α
  | [] => []
  | x :: xs => x :: (distinct key xs).filter (fun y => key y != key x)

theorem Is.pure {α : Type} {a b : α} (h : a = b) : Is (some a) b := by
  intro v hv; cases hv; exact h

theorem Is.bind {α β : Type} {x : Option α} {a : α} {f : α → Option β} {b : β} (hx : Is x a) (hf : Is (f a) b) :
    Is (x.bind f) b := by
  intro v hv
  cases x with
  | none => cases hv
  | some y => have := hx y rfl; subst this; exact hf v hv

theorem fits_is (x : ℤ) : Is (fits x) x := by
  intro v hv; unfold fits at hv; split at hv <;> simp_all

theorem fitsQ_is (x : ℚ) : Is (fitsQ x) x := by
  intro v hv; unfold fitsQ at hv; split at hv <;> simp_all

theorem fitsF_is (x : ℚ) : Is (fitsF x) x := by
  intro v hv; unfold fitsF at hv; split at hv <;> simp_all

theorem Is.and {x y : Option Bool} {a b : Bool} (hx : Is x a) (hy : Is y b) : Is (rust.and x y) (a && b) :=
  hx.bind (by cases a; exact Is.pure rfl; exact hy)

theorem Is.or {x y : Option Bool} {a b : Bool} (hx : Is x a) (hy : Is y b) : Is (rust.or x y) (a || b) :=
  hx.bind (by cases a; exact hy; exact Is.pure rfl)

theorem Is.choose {α : Type} {c : Option Bool} {x y : Option α} {k : Bool} {a b : α} (hc : Is c k) (hx : Is x a)
    (hy : Is y b) : Is (rust.choose c x y) (bif k then a else b) :=
  hc.bind (by cases k; exact hy; exact hx)

theorem Is.map {α β : Type} {f : α → β} {x : Option α} {a : α} (hx : Is x a) : Is (rust.map f x) (f a) :=
  hx.bind (Is.pure rfl)

theorem Is.map2 {α β γ : Type} {f : α → β → γ} {x : Option α} {y : Option β} {a : α} {b : β} (hx : Is x a)
    (hy : Is y b) : Is (rust.map2 f x y) (f a b) :=
  hx.bind (hy.bind (Is.pure rfl))

theorem Is.fit2 {α β γ : Type} {fit : γ → Option γ} (hfit : ∀ c, Is (fit c) c) {f : α → β → γ} {x : Option α}
    {y : Option β} {a : α} {b : β} (hx : Is x a) (hy : Is y b) : Is (rust.fit2 fit f x y) (f a b) :=
  hx.bind (hy.bind (hfit _))

theorem Is.fit1 {α β : Type} {fit : β → Option β} (hfit : ∀ c, Is (fit c) c) {f : α → β} {x : Option α} {a : α}
    (hx : Is x a) : Is (rust.fit1 fit f x) (f a) :=
  hx.bind (hfit _)

theorem Is.fit3 {α β γ δ : Type} {fit : δ → Option δ} (hfit : ∀ c, Is (fit c) c) {f : α → β → γ → δ} {x : Option α}
    {y : Option β} {z : Option γ} {a : α} {b : β} {c : γ} (hx : Is x a) (hy : Is y b) (hz : Is z c) :
    Is (rust.fit3 fit f x y z) (f a b c) :=
  hx.bind (hy.bind (hz.bind (hfit _)))

theorem Is.quotient {α : Type} [Zero α] [DecidableEq α] {fit : α → Option α} (hfit : ∀ c, Is (fit c) c)
    {f : α → α → α} {x y : Option α} {a b : α} (hx : Is x a) (hy : Is y b) : Is (rust.quotient fit f x y) (f a b) := by
  refine hx.bind (hy.bind ?_)
  split
  · intro v hv; cases hv
  · exact hfit _

theorem Is.any {α : Type} {p : α → Option Bool} {q : α → Bool} {l m : List α} (hl : l = m) (h : ∀ x, Is (p x) (q x)) :
    Is (rust.any p l) (m.any q) := by
  subst hl
  induction l with
  | nil => exact Is.pure rfl
  | cons x xs ih =>
    refine (h x).bind ?_
    cases hq : q x
    · simpa [hq] using ih
    · exact Is.pure (by simp [hq])

theorem Is.all {α : Type} {p : α → Option Bool} {q : α → Bool} {l m : List α} (hl : l = m) (h : ∀ x, Is (p x) (q x)) :
    Is (rust.all p l) (m.all q) := by
  subst hl
  induction l with
  | nil => exact Is.pure rfl
  | cons x xs ih =>
    refine (h x).bind ?_
    cases hq : q x
    · exact Is.pure (by simp [hq])
    · simpa [hq] using ih

theorem distinct_subset {α κ : Type} [DecidableEq κ] (key : α → κ) (l : List α) : ∀ x ∈ distinct key l, x ∈ l := by
  induction l with
  | nil => simp [distinct]
  | cons y ys ih =>
    intro x hx
    simp only [distinct, List.mem_cons, List.mem_filter] at hx
    rcases hx with rfl | ⟨h, _⟩
    · simp
    · exact List.mem_cons_of_mem _ (ih x h)

theorem distinct_covers {α κ : Type} [DecidableEq κ] (key : α → κ) (l : List α) :
    ∀ x ∈ l, ∃ y ∈ distinct key l, key y = key x := by
  induction l with
  | nil => simp
  | cons y ys ih =>
    intro x hx
    by_cases h : key x = key y
    · exact ⟨y, by simp [distinct], h.symm⟩
    · rcases List.mem_cons.mp hx with rfl | hx
      · exact absurd rfl h
      · obtain ⟨z, hz, hk⟩ := ih x hx
        exact ⟨z, by simp [distinct, hz, hk, h], hk⟩

/-- What is asked of an element depends on its key alone, so asking the first element of each key is enough. -/
theorem Is.any_distinct {α κ : Type} [DecidableEq κ] {key : α → κ} {p : α → Option Bool} {q : α → Bool}
    {l m : List α} (hl : l = m) (h : ∀ x, Is (p x) (q x)) (hk : ∀ x y, key x = key y → q x = q y) :
    Is (rust.any p (distinct key l)) (m.any q) := by
  have same : (distinct key l).any q = m.any q := by
    subst hl
    rw [Bool.eq_iff_iff, List.any_eq_true, List.any_eq_true]
    constructor
    · rintro ⟨x, hx, hq⟩; exact ⟨x, distinct_subset key l x hx, hq⟩
    · rintro ⟨x, hx, hq⟩
      obtain ⟨y, hy, hyx⟩ := distinct_covers key l x hx
      exact ⟨y, hy, (hk y x hyx).trans hq⟩
  rw [← same]; exact Is.any rfl h

theorem Is.all_distinct {α κ : Type} [DecidableEq κ] {key : α → κ} {p : α → Option Bool} {q : α → Bool}
    {l m : List α} (hl : l = m) (h : ∀ x, Is (p x) (q x)) (hk : ∀ x y, key x = key y → q x = q y) :
    Is (rust.all p (distinct key l)) (m.all q) := by
  have same : (distinct key l).all q = m.all q := by
    subst hl
    rw [Bool.eq_iff_iff, List.all_eq_true, List.all_eq_true]
    constructor
    · intro ha x hx
      obtain ⟨y, hy, hyx⟩ := distinct_covers key l x hx
      exact (hk y x hyx).symm.trans (ha y hy)
    · intro ha x hx; exact ha x (distinct_subset key l x hx)
  rw [← same]; exact Is.all rfl h

theorem countFrom_is {α : Type} {p : α → Option Bool} {q : α → Bool} (h : ∀ x, Is (p x) (q x)) (l : List α) (n : ℤ) :
    Is (countFrom p l n) (n + ((l.filter q).length : ℤ)) := by
  induction l generalizing n with
  | nil => exact Is.pure (by simp)
  | cons x xs ih =>
    refine (h x).bind ?_
    cases hq : q x
    · simpa [hq] using ih n
    · have := ih (n + 1)
      simp only [List.filter_cons, hq, if_true, List.length_cons, cond_true]
      push_cast
      convert this using 1
      ring

theorem Is.count {α : Type} {p : α → Option Bool} {q : α → Bool} {l m : List α} (hl : l = m)
    (h : ∀ x, Is (p x) (q x)) : Is (countFrom p l 0) ((m.filter q).length : ℤ) := by
  subst hl; simpa using countFrom_is h l 0

theorem Is.count_all {α : Type} {l m : List α} (hl : l = m) :
    Is (countFrom (fun _ => some true) l 0) (m.length : ℤ) := by
  simpa using Is.count (q := fun _ => true) hl (fun _ => Is.pure rfl)

theorem sumFrom_is {α β : Type} [AddCommMonoid β] {fit : β → Option β} (hfit : ∀ c, Is (fit c) c)
    {p : α → Option Bool} {q : α → Bool} {f : α → Option β} {g : α → β} (h : ∀ x, Is (p x) (q x))
    (hf : ∀ x, Is (f x) (g x)) (l : List α) (n : β) :
    Is (sumFrom fit p f l n) (n + ((l.filter q).map g).sum) := by
  induction l generalizing n with
  | nil => exact Is.pure (by simp)
  | cons x xs ih =>
    refine (h x).bind ?_
    cases hq : q x
    · simpa [hq] using ih n
    · have := ((hf x).bind (f := fun b => fit (n + b)) (hfit (n + g x))).bind (f := sumFrom fit p f xs) (ih (n + g x))
      simpa [hq, add_assoc] using this

theorem Is.sum {α β : Type} [AddCommMonoid β] {fit : β → Option β} (hfit : ∀ c, Is (fit c) c)
    {p : α → Option Bool} {q : α → Bool} {f : α → Option β} {g : α → β} {l m : List α} (hl : l = m)
    (h : ∀ x, Is (p x) (q x)) (hf : ∀ x, Is (f x) (g x)) :
    Is (sumFrom fit p f l 0) ((m.filter q).map g).sum := by
  subst hl; simpa using sumFrom_is hfit h hf l 0

theorem Is.sum_all {α β : Type} [AddCommMonoid β] {fit : β → Option β} (hfit : ∀ c, Is (fit c) c) {f : α → Option β}
    {g : α → β} {l m : List α} (hl : l = m) (hf : ∀ x, Is (f x) (g x)) :
    Is (sumFrom fit (fun _ => some true) f l 0) (m.map g).sum := by
  simpa using Is.sum (q := fun _ => true) hfit hl (fun _ => Is.pure rfl) hf

theorem Is.collect {α β : Type} {p : α → Option Bool} {q : α → Bool} {f : α → Option β} {g : α → β} {l m : List α}
    (hl : l = m) (h : ∀ x, Is (p x) (q x)) (hf : ∀ x, Is (f x) (g x)) :
    Is (rust.collect p f l) ((m.filter q).map g) := by
  subst hl
  induction l with
  | nil => exact Is.pure rfl
  | cons x xs ih =>
    refine (h x).bind ?_
    cases hq : q x
    · simpa [hq] using ih
    · have := (hf x).bind (f := fun b => (rust.collect p f xs).bind fun l => some (b :: l)) (ih.bind (Is.pure rfl))
      simpa [hq] using this

theorem Is.collect_all {α β : Type} {f : α → Option β} {g : α → β} {l m : List α} (hl : l = m)
    (hf : ∀ x, Is (f x) (g x)) : Is (rust.collect (fun _ => some true) f l) (m.map g) := by
  simpa using Is.collect (q := fun _ => true) hl (fun _ => Is.pure rfl) hf

end verkodo.rust
