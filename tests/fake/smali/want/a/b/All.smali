.class public La/b/All;
.super Ljava/lang/Object;
.source "All.java"

# interfaces
.implements La/b/Def;
.implements Ljava/lang/Runnable;


# annotations
.annotation runtime La/b/Ann;
    d = -0.0
    f = Infinityf
    i = 0x9
    s = "\u0000\n\"\\\' \ud83d\ude00 \ud800 \u00e9"
    subs = {
        .subannotation La/b/Sub;
            value = "1"
        .end subannotation,
        .subannotation La/b/Sub;
            value = "2"
        .end subannotation
    }
.end annotation

.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        La/b/All$In;
    }
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "<T::",
        "Ljava/lang/Comparable<",
        "TT;>;>",
        "Ljava/lang/Object;",
        "La/b/Def;",
        "Ljava/lang/Runnable;"
    }
.end annotation


# static fields
.field static final synthetic $assertionsDisabled:Z = false

.field static final B:B = -0x5t

.field static final C:C = '\u1234'

.field static final C2:C = '\''

.field static final D:D = 1.0E300

.field static final F:F = NaNf

.field static final F2:F = 1.0E-45f

.field static final I:I = -0x80000000

.field static final L:J = -0x8000000000000000L

.field static final NUL:Ljava/lang/String; = null

.field static final S:S = -0x12cs

.field static final STR:Ljava/lang/String; = "tab\t\"quote\" \u2028 \uffff"

.field static final Z:Z = true

.field static ba:[B

.field static ca:[C

.field static da:[D

.field static fa:[F

.field static ia:[I

.field static la:[J

.field static sa:[S

.field static seven:I

.field static za:[Z

.field static zero:I


# instance fields
.field protected gen:Ljava/util/List;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Ljava/util/List<",
            "Ljava/util/Map<",
            "Ljava/lang/String;",
            "TT;>;>;"
        }
    .end annotation
.end field

.field transient tr:Ljava/lang/Object;

.field volatile vol:I
    .annotation runtime Ljava/lang/Deprecated;
    .end annotation
.end field


# direct methods
.method static constructor <clinit>()V
    .locals 5

    .line 11
    nop

    .line 14
    const/4 v0, 0x0

    sput-object v0, La/b/All;->NUL:Ljava/lang/String;

    const/4 v0, 0x0

    sput v0, La/b/All;->zero:I

    const/4 v0, 0x7

    sput v0, La/b/All;->seven:I

    .line 21
    const/4 v0, -0x4

    const/4 v1, 0x5

    const/4 v2, 0x1

    const/4 v3, 0x2

    const/4 v4, 0x3

    filled-new-array {v2, v3, v4, v0, v1}, [I

    move-result-object v0

    sput-object v0, La/b/All;->ia:[I

    new-array v0, v4, [J

    fill-array-data v0, :array_0

    sput-object v0, La/b/All;->la:[J

    new-array v0, v4, [B

    fill-array-data v0, :array_1

    sput-object v0, La/b/All;->ba:[B

    new-array v0, v4, [C

    fill-array-data v0, :array_2

    sput-object v0, La/b/All;->ca:[C

    new-array v0, v3, [D

    fill-array-data v0, :array_3

    sput-object v0, La/b/All;->da:[D

    new-array v0, v4, [F

    fill-array-data v0, :array_4

    sput-object v0, La/b/All;->fa:[F

    new-array v0, v4, [S

    fill-array-data v0, :array_5

    sput-object v0, La/b/All;->sa:[S

    new-array v0, v4, [Z

    fill-array-data v0, :array_6

    sput-object v0, La/b/All;->za:[Z

    return-void

    nop

    :array_0
    .array-data 8
        0x10000000000L
        -0x2
        0x3
    .end array-data

    :array_1
    .array-data 1
        0x1t
        0x2t
        0x3t
    .end array-data

    :array_2
    .array-data 2
        0x61s
        0x62s
        0x63s
    .end array-data

    nop

    :array_3
    .array-data 8
        0x3ff8000000000000L
        0x4004000000000000L
    .end array-data

    :array_4
    .array-data 4
        0x3f800000
        -0x40800000
        0x0
    .end array-data

    :array_5
    .array-data 2
        0x1s
        -0x2s
        0x3s
    .end array-data

    nop

    :array_6
    .array-data 1
        0x1t
        0x0t
        0x1t
    .end array-data
.end method

.method public constructor <init>()V
    .locals 0

    .line 12
    .local p0, "this":La/b/All;, "La/b/All<TT;>;"
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method private synthetic lambda$lam$0(Ljava/lang/String;)Ljava/lang/String;
    .locals 1
    .param p1, "p"    # Ljava/lang/String;

    .line 23
    .local p0, "this":La/b/All;, "La/b/All<TT;>;"
    iget-object v0, p0, La/b/All;->tr:Ljava/lang/Object;

    invoke-static {v0}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object v0

    invoke-custom {p1, v0}, call_site_2("makeConcatWithConstants", (Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;, "\u0001\u0001")@Ljava/lang/invoke/StringConcatFactory;->makeConcatWithConstants(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/invoke/CallSite;

    move-result-object v0

    return-object v0
.end method

.method static many(IIIIIIII)I
    .locals 2
    .param p0, "a"    # I
    .param p1, "b"    # I
    .param p2, "c"    # I
    .param p3, "d"    # I
    .param p4, "e"    # I
    .param p5, "f"    # I
    .param p6, "g"    # I
    .param p7, "h"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c",
            "d",
            "e",
            "f",
            "g",
            "h"
        }
    .end annotation

    .line 28
    move v1, p7

    move p7, p0

    move p0, p1

    move p1, p2

    move p2, p3

    move p3, p4

    move p4, p5

    move p5, p6

    move p6, v1

    .local p0, "b":I
    .local p1, "c":I
    .local p2, "d":I
    .local p3, "e":I
    .local p4, "f":I
    .local p5, "g":I
    .local p6, "h":I
    .local p7, "a":I
    invoke-static/range {p0 .. p7}, La/b/All;->many(IIIIIIII)I

    move-result v0

    add-int/2addr v0, p7

    return v0
.end method


# virtual methods
.method arr(I)[Ljava/lang/Object;
    .locals 5
    .param p1, "n"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    .line 31
    .local p0, "this":La/b/All;, "La/b/All<TT;>;"
    const/4 v0, 0x2

    new-array v0, v0, [I

    const/4 v1, 0x1

    const/4 v2, 0x3

    aput v2, v0, v1

    const/4 v2, 0x0

    aput p1, v0, v2

    const-class v3, Ljava/lang/Object;

    invoke-static {v3, v0}, Ljava/lang/reflect/Array;->newInstance(Ljava/lang/Class;[I)Ljava/lang/Object;

    move-result-object v0

    check-cast v0, [[Ljava/lang/Object;

    .local v0, "q":[[Ljava/lang/Object;
    aget-object v3, v0, v2

    const-string v4, "s"

    aput-object v4, v3, v1

    aget-object v1, v0, v2

    return-object v1
.end method

.method cat(ILjava/lang/Object;)Ljava/lang/String;
    .locals 1
    .param p1, "a"    # I
    .param p2, "o"    # Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "o"
        }
    .end annotation

    .line 29
    .local p0, "this":La/b/All;, "La/b/All<TT;>;"
    invoke-static {p2}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object v0

    invoke-custom {p1, v0}, call_site_0("makeConcatWithConstants", (ILjava/lang/String;)Ljava/lang/String;, "a\u0001\u0001c")@Ljava/lang/invoke/StringConcatFactory;->makeConcatWithConstants(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/invoke/CallSite;

    move-result-object v0

    return-object v0
.end method

.method inst(Ljava/lang/Object;)Z
    .locals 2
    .param p1, "o"    # Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 30
    .local p0, "this":La/b/All;, "La/b/All<TT;>;"
    instance-of v0, p1, La/b/All;

    if-eqz v0, :cond_0

    move-object v0, p1

    check-cast v0, La/b/All;

    iget v0, v0, La/b/All;->vol:I

    const/4 v1, 0x3

    if-ne v0, v1, :cond_0

    const/4 v0, 0x1

    goto :goto_0

    :cond_0
    const/4 v0, 0x0

    :goto_0
    return v0
.end method

.method lam(Ljava/lang/String;)Ljava/util/function/Supplier;
    .locals 1
    .param p1, "p"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "p"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/lang/String;",
            ")",
            "Ljava/util/function/Supplier<",
            "Ljava/lang/String;",
            ">;"
        }
    .end annotation

    .line 23
    .local p0, "this":La/b/All;, "La/b/All<TT;>;"
    invoke-custom {p0, p1}, call_site_1("get", (La/b/All;Ljava/lang/String;)Ljava/util/function/Supplier;, ()Ljava/lang/Object;, invoke-instance@La/b/All;->lambda$lam$0(Ljava/lang/String;)Ljava/lang/String;, ()Ljava/lang/String;)@Ljava/lang/invoke/LambdaMetafactory;->metafactory(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;

    move-result-object v0

    return-object v0
.end method

.method maths(IJFD)D
    .locals 16
    .param p1, "a"    # I
    .param p2, "b"    # J
    .param p4, "c"    # F
    .param p5, "d"    # D
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c",
            "d"
        }
    .end annotation

    .line 27
    .local p0, "this":La/b/All;, "La/b/All<TT;>;"
    move/from16 v0, p1

    move-wide/from16 v1, p2

    mul-int/lit8 v3, v0, 0x7

    shl-int/lit8 v4, v0, 0x3

    add-int/2addr v3, v4

    ushr-int/lit8 v4, v0, 0x2

    sub-int/2addr v3, v4

    and-int/lit16 v4, v0, 0xff

    xor-int/2addr v3, v4

    rem-int/lit8 v4, v0, 0x5

    const/4 v5, 0x3

    div-int/2addr v4, v5

    or-int/2addr v3, v4

    .local v3, "x":I
    xor-int/lit8 v3, v3, 0x5

    rsub-int/lit8 v3, v3, 0x9

    rsub-int v3, v3, 0x2328

    not-int v3, v3

    neg-int v3, v3

    int-to-long v6, v3

    mul-long/2addr v6, v1

    shr-long v4, v1, v5

    sub-long/2addr v6, v4

    not-long v4, v1

    xor-long/2addr v4, v6

    .local v4, "y":J
    neg-long v4, v4

    long-to-float v6, v4

    mul-float v6, v6, p4

    const/high16 v7, 0x40400000

    rem-float/2addr v6, v7

    .local v6, "z":F
    float-to-double v7, v6

    div-double v7, p5, v7

    const-wide/high16 v9, 0x4059000000000000L

    sub-double/2addr v7, v9

    .local v7, "w":D
    neg-double v7, v7

    int-to-byte v9, v3

    long-to-int v10, v4

    int-to-short v10, v10

    add-int/2addr v9, v10

    int-to-char v10, v0

    add-int/2addr v9, v10

    float-to-int v10, v6

    add-int/2addr v9, v10

    int-to-long v9, v9

    double-to-long v11, v7

    add-long/2addr v9, v11

    cmp-long v11, v1, v4

    const/4 v12, 0x1

    const/4 v13, 0x0

    if-lez v11, :cond_0

    move v11, v12

    goto :goto_0

    :cond_0
    move v11, v13

    :goto_0
    int-to-long v14, v11

    add-long/2addr v9, v14

    cmpl-float v11, p4, v6

    if-lez v11, :cond_1

    move v11, v12

    goto :goto_1

    :cond_1
    move v11, v13

    :goto_1
    int-to-long v14, v11

    add-long/2addr v9, v14

    cmpg-double v11, p5, v7

    if-gez v11, :cond_2

    goto :goto_2

    :cond_2
    move v12, v13

    :goto_2
    int-to-long v11, v12

    add-long/2addr v9, v11

    const-wide v11, 0x7fffffffffffffffL

    add-long/2addr v9, v11

    const-wide/32 v11, 0x10000

    add-long/2addr v9, v11

    const-wide/32 v11, 0x12340000

    add-long/2addr v9, v11

    const-wide/32 v11, 0xbc614e

    add-long/2addr v9, v11

    long-to-double v9, v9

    return-wide v9
.end method

.method native nat(IJ)I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation
.end method

.method poly(Ljava/lang/invoke/MethodHandle;)Ljava/lang/Object;
    .locals 4
    .param p1, "h"    # Ljava/lang/invoke/MethodHandle;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "h"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/Throwable;
        }
    .end annotation

    .line 25
    .local p0, "this":La/b/All;, "La/b/All<TT;>;"
    const-string v0, "x"

    const-wide/16 v1, 0x4

    const/4 v3, 0x3

    invoke-polymorphic {p1, v3, v0, v1, v2}, Ljava/lang/invoke/MethodHandle;->invokeExact([Ljava/lang/Object;)Ljava/lang/Object;, (ILjava/lang/String;J)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method polyMany(Ljava/lang/invoke/MethodHandle;)V
    .locals 12
    .param p1, "h"    # Ljava/lang/invoke/MethodHandle;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "h"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/Throwable;
        }
    .end annotation

    .line 26
    .local p0, "this":La/b/All;, "La/b/All<TT;>;"
    const-wide/16 v9, 0x5

    const/4 v11, 0x6

    const/4 v1, 0x1

    const-wide/16 v2, 0x2

    const-wide/high16 v4, 0x4008000000000000L

    const-string v6, "x"

    const-wide/16 v7, 0x4

    move-object v0, p1

    .end local p1    # "h":Ljava/lang/invoke/MethodHandle;
    .local v0, "h":Ljava/lang/invoke/MethodHandle;
    invoke-polymorphic/range {v0 .. v11}, Ljava/lang/invoke/MethodHandle;->invoke([Ljava/lang/Object;)Ljava/lang/Object;, (IJDLjava/lang/String;JJI)V

    return-void
.end method

.method ref()Ljava/util/function/Function;
    .locals 1
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/function/Function<",
            "Ljava/lang/String;",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation

    .line 24
    .local p0, "this":La/b/All;, "La/b/All<TT;>;"
    invoke-custom {}, call_site_3("apply", ()Ljava/util/function/Function;, (Ljava/lang/Object;)Ljava/lang/Object;, invoke-static@Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I, (Ljava/lang/String;)Ljava/lang/Integer;)@Ljava/lang/invoke/LambdaMetafactory;->metafactory(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;

    move-result-object v0

    return-object v0
.end method

.method public run()V
    .locals 3

    .line 32
    .local p0, "this":La/b/All;, "La/b/All<TT;>;"
    new-instance v0, La/b/All$1Local;

    invoke-direct {v0, p0}, La/b/All$1Local;-><init>(La/b/All;)V

    new-instance v0, La/b/All$1;

    invoke-direct {v0, p0}, La/b/All$1;-><init>(La/b/All;)V

    invoke-virtual {v0}, Ljava/lang/Object;->hashCode()I

    const/4 v0, 0x0

    .local v0, "i":I
    :goto_0
    const/16 v1, 0xa

    if-ge v0, v1, :cond_1

    const/4 v1, 0x5

    if-ne v0, v1, :cond_0

    goto :goto_1

    :cond_0
    invoke-custom {v0}, call_site_4("makeConcatWithConstants", (I)Ljava/lang/String;, "\u0001")@Ljava/lang/invoke/StringConcatFactory;->makeConcatWithConstants(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/invoke/CallSite;

    move-result-object v1

    .local v1, "t":Ljava/lang/String;
    sget-object v2, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v2, v1}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V

    .end local v1    # "t":Ljava/lang/String;
    :goto_1
    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    .end local v0    # "i":I
    :cond_1
    new-instance v0, Ljava/lang/IllegalStateException;

    invoke-direct {v0}, Ljava/lang/IllegalStateException;-><init>()V

    throw v0
.end method

.method sw(I)I
    .locals 1
    .param p1, "x"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 18
    .local p0, "this":La/b/All;, "La/b/All<TT;>;"
    packed-switch p1, :pswitch_data_0

    const/4 v0, 0x0

    return v0

    :pswitch_0
    const/4 v0, 0x1

    return v0

    :pswitch_1
    const/4 v0, 0x7

    return v0

    :pswitch_2
    const/4 v0, 0x6

    return v0

    :pswitch_3
    const/4 v0, 0x5

    return v0

    nop

    :pswitch_data_0
    .packed-switch 0x1
        :pswitch_3
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method sw2(I)I
    .locals 1
    .param p1, "x"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 19
    .local p0, "this":La/b/All;, "La/b/All<TT;>;"
    sparse-switch p1, :sswitch_data_0

    const/4 v0, 0x0

    return v0

    :sswitch_0
    const/4 v0, 0x7

    return v0

    :sswitch_1
    const/4 v0, 0x6

    return v0

    :sswitch_2
    const/4 v0, 0x5

    return v0

    nop

    :sswitch_data_0
    .sparse-switch
        -0x186a0 -> :sswitch_2
        0x2 -> :sswitch_1
        0x493e0 -> :sswitch_0
    .end sparse-switch
.end method

.method swBoth(Ljava/lang/String;)I
    .locals 2
    .param p1, "s"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .line 20
    .local p0, "this":La/b/All;, "La/b/All<TT;>;"
    invoke-virtual {p1}, Ljava/lang/String;->hashCode()I

    move-result v0

    const/4 v1, 0x1

    sparse-switch v0, :sswitch_data_0

    :cond_0
    goto :goto_0

    :sswitch_0
    const-string v0, "bb"

    invoke-virtual {p1, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    move v0, v1

    goto :goto_1

    :sswitch_1
    const-string v0, "a"

    invoke-virtual {p1, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    const/4 v0, 0x0

    goto :goto_1

    :goto_0
    const/4 v0, -0x1

    :goto_1
    packed-switch v0, :pswitch_data_0

    const/4 v0, 0x3

    invoke-virtual {p0, v0}, La/b/All;->sw(I)I

    move-result v0

    return v0

    :pswitch_0
    const/4 v0, 0x2

    return v0

    :pswitch_1
    return v1

    :sswitch_data_0
    .sparse-switch
        0x61 -> :sswitch_1
        0xc40 -> :sswitch_0
    .end sparse-switch

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method declared-synchronized sy(ILjava/lang/String;)V
    .locals 1
    .param p1, "a"    # I
    .param p2, "b"    # Ljava/lang/String;
        .annotation runtime La/b/Ann;
        .end annotation
    .end param
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    .local p0, "this":La/b/All;, "La/b/All<TT;>;"
    monitor-enter p0

    .line 17
    :try_start_0
    monitor-enter p0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_2

    :try_start_1
    iget v0, p0, La/b/All;->vol:I

    add-int/lit8 v0, v0, 0x1

    iput v0, p0, La/b/All;->vol:I

    monitor-exit p0
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    monitor-exit p0

    return-void

    :catchall_0
    move-exception v0

    :goto_0
    :try_start_2
    monitor-exit p0
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_1

    :try_start_3
    throw v0

    .end local p0    # "this":La/b/All;, "La/b/All<TT;>;"
    :catchall_1
    move-exception v0

    goto :goto_0

    .line 17
    .end local p1    # "a":I
    .end local p2    # "b":Ljava/lang/String;
    :catchall_2
    move-exception p1

    monitor-exit p0
    :try_end_3
    .catchall {:try_start_3 .. :try_end_3} :catchall_2

    throw p1
.end method

.method varargs tryit(Ljava/lang/String;[I)J
    .locals 10
    .param p1, "s"    # Ljava/lang/String;
    .param p2, "more"    # [I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "s",
            "more"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/Exception;
        }
    .end annotation

    .line 22
    .local p0, "this":La/b/All;, "La/b/All<TT;>;"
    const-wide/16 v0, 0x0

    .local v0, "r":J
    :try_start_0
    invoke-static {p1}, Ljava/lang/Long;->parseLong(Ljava/lang/String;)J

    move-result-wide v2
    :try_end_0
    .catch Ljava/lang/NumberFormatException; {:try_start_0 .. :try_end_0} :catch_3
    .catchall {:try_start_0 .. :try_end_0} :catchall_1

    .end local v0    # "r":J
    .local v2, "r":J
    const/4 v0, 0x0

    const-wide/16 v4, 0x2

    :try_start_1
    aget v0, p2, v0
    :try_end_1
    .catch Ljava/lang/ArrayIndexOutOfBoundsException; {:try_start_1 .. :try_end_1} :catch_2
    .catch Ljava/lang/NullPointerException; {:try_start_1 .. :try_end_1} :catch_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    int-to-long v0, v0

    add-long/2addr v2, v0

    :goto_0
    mul-long/2addr v2, v4

    goto :goto_2

    :catchall_0
    move-exception v0

    mul-long v1, v2, v4

    .end local v2    # "r":J
    .end local p1    # "s":Ljava/lang/String;
    .end local p2    # "more":[I
    :try_start_2
    throw v0
    :try_end_2
    .catch Ljava/lang/NumberFormatException; {:try_start_2 .. :try_end_2} :catch_0
    .catchall {:try_start_2 .. :try_end_2} :catchall_2

    .local v1, "r":J
    .restart local p1    # "s":Ljava/lang/String;
    .restart local p2    # "more":[I
    :catch_0
    move-exception v0

    goto :goto_3

    .end local v1    # "r":J
    .restart local v2    # "r":J
    :catch_1
    move-exception v0

    goto :goto_1

    :catch_2
    move-exception v0

    .local v0, "e":Ljava/lang/RuntimeException;
    :goto_1
    const-wide/16 v6, 0x1

    sub-long/2addr v2, v6

    .end local v0    # "e":Ljava/lang/RuntimeException;
    goto :goto_0

    :goto_2
    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v0, v2, v3}, Ljava/io/PrintStream;->println(J)V

    goto :goto_4

    .end local v2    # "r":J
    .local v0, "r":J
    :catchall_1
    move-exception v2

    move-wide v8, v0

    move-object v0, v2

    move-wide v1, v8

    goto :goto_5

    :catch_3
    move-exception v2

    move-wide v8, v0

    move-object v0, v2

    move-wide v1, v8

    .local v0, "e":Ljava/lang/NumberFormatException;
    .restart local v1    # "r":J
    :goto_3
    :try_start_3
    invoke-virtual {v0}, Ljava/lang/NumberFormatException;->getMessage()Ljava/lang/String;

    move-result-object v3

    .local v3, "msg":Ljava/lang/String;
    sget-object v4, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v4, v3}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V
    :try_end_3
    .catchall {:try_start_3 .. :try_end_3} :catchall_2

    .end local v0    # "e":Ljava/lang/NumberFormatException;
    .end local v3    # "msg":Ljava/lang/String;
    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v0, v1, v2}, Ljava/io/PrintStream;->println(J)V

    move-wide v2, v1

    .end local v1    # "r":J
    .restart local v2    # "r":J
    :goto_4
    return-wide v2

    .end local v2    # "r":J
    .restart local v1    # "r":J
    :catchall_2
    move-exception v0

    :goto_5
    sget-object v3, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v3, v1, v2}, Ljava/io/PrintStream;->println(J)V

    throw v0
.end method

.method wide()V
    .locals 27

    .line 34
    .local p0, "this":La/b/All;, "La/b/All<TT;>;"
    const-wide/16 v0, 0x1

    .local v0, "a":J
    const-wide/16 v2, 0x2

    .local v2, "b":J
    const-wide/16 v4, 0x3

    .local v4, "c":J
    const-wide/16 v6, 0x4

    .local v6, "d":J
    const-wide/16 v8, 0x5

    .local v8, "e":J
    const-wide/16 v10, 0x6

    .local v10, "f":J
    const-wide/16 v12, 0x7

    .local v12, "g":J
    const-wide/16 v14, 0x8

    .local v14, "h":J
    const-wide/16 v16, 0x9

    .local v16, "i":J
    mul-long v18, v2, v4

    add-long v18, v0, v18

    sub-long v18, v18, v6

    mul-long v20, v8, v10

    add-long v18, v18, v20

    sub-long v18, v18, v12

    mul-long v20, v14, v16

    move-wide/from16 v22, v2

    .end local v2    # "b":J
    .local v22, "b":J
    add-long v2, v18, v20

    long-to-double v2, v2

    move-wide/from16 v18, v4

    .end local v4    # "c":J
    .local v2, "z":D
    .local v18, "c":J
    long-to-int v4, v0

    double-to-int v5, v2

    move-wide/from16 v20, v0

    .end local v0    # "a":J
    .local v20, "a":J
    const/4 v0, 0x3

    filled-new-array {v4, v5, v0}, [I

    move-result-object v0

    .local v0, "q":[I
    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    array-length v4, v0

    int-to-double v4, v4

    add-double/2addr v4, v2

    invoke-virtual {v1, v4, v5}, Ljava/io/PrintStream;->println(D)V

    const v1, 0x3dcccccd

    .local v1, "ff":F
    const/16 v4, 0x78

    .local v4, "cc":C
    add-int/lit8 v5, v4, 0x1

    int-to-char v4, v5

    int-to-short v5, v4

    move-object/from16 v24, v0

    .end local v0    # "q":[I
    .local v5, "ss":S
    .local v24, "q":[I
    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;

    move/from16 v25, v1

    .end local v1    # "ff":F
    .local v25, "ff":F
    int-to-float v1, v4

    mul-float v1, v1, v25

    move/from16 v26, v1

    int-to-float v1, v5

    mul-float v1, v1, v26

    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(F)V

    return-void
.end method
